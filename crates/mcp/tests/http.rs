use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Endpoint(Child, String);
impl Endpoint {
    fn launch() -> Self {
        let mut p = Command::new(env!("CARGO_BIN_EXE_demon-planner-mcp"))
            .args([
                "--http-port",
                "0",
                "--exit-on-stdin-eof",
                "--without-calculations",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(p.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let addr = line.trim().strip_prefix("MCP_HTTP_READY http://").unwrap();
        Self(p, addr.strip_suffix("/mcp").unwrap().into())
    }
    fn request(&self, method: &str, headers: &str, body: &str) -> (u16, Option<Value>) {
        let request = format!(
            "{method} /mcp HTTP/1.1\r\nHost: {}\r\nAccept: application/json, text/event-stream\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}\r\n{body}",
            self.1,
            body.len()
        );
        self.raw(&request)
    }
    fn raw(&self, request: &str) -> (u16, Option<Value>) {
        let mut s = TcpStream::connect(&self.1).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        if let Err(e) = s.read_to_string(&mut response) {
            assert_eq!(e.kind(), std::io::ErrorKind::ConnectionReset);
            assert!(response.starts_with("HTTP/1.1 "), "{e}");
        }
        let (head, body) = response.split_once("\r\n\r\n").unwrap_or_else(|| {
            panic!(
                "Incomplete HTTP response to {} ({} bytes received): {:?}",
                request.lines().next().unwrap_or("empty"),
                response.len(),
                response
            )
        });
        (
            head.split_whitespace().nth(1).unwrap().parse().unwrap(),
            (!body.is_empty()).then(|| serde_json::from_str(body).unwrap()),
        )
    }
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn duplicate_json_rpc_fields_are_refused_over_http() {
    let ep = Endpoint::launch();
    let ambiguous = r#"{"jsonrpc":"2.0","id":1,"method":"not-initialize","method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"ambiguous","version":"1"}}}"#;
    let (status, response) = ep.request("POST", "", ambiguous);
    assert_eq!(status, 200);
    assert_eq!(response.unwrap()["error"]["code"], -32700);
    let valid = r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"valid","version":"1"}}}"#;
    assert!(ep.request("POST", "", valid).1.unwrap()["result"].is_object());
}
#[test]
fn native_http_initialize_list_call_lifecycle_and_origin() {
    let mut ep = Endpoint::launch();
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"native-http-test","version":"1"}}});
    let (status, data) = ep.request("POST", "", &init.to_string());
    assert_eq!(status, 200);
    assert_eq!(data.unwrap()["result"]["protocolVersion"], "2025-11-25");
    let version = "MCP-Protocol-Version: 2025-11-25\r\n";
    assert_eq!(
        ep.request(
            "POST",
            version,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
        ),
        (202, None)
    );
    let list = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
    let (status, data) = ep.request("POST", version, list);
    assert_eq!(status, 200);
    let list_data = data.unwrap();
    let tools = list_data["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "planned_profile");
    let (status,data) = ep.request("POST",version,r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"planned_profile","arguments":{}}}"#);
    assert_eq!(status, 200);
    assert_eq!(data.unwrap()["result"]["structuredContent"]["level"], 90);
    let (_,data)=ep.request("POST",version,r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"planned_calculations","arguments":{"section":"entangle"}}}"#);
    assert_eq!(data.unwrap()["error"]["code"], -32602);
    assert_eq!(
        ep.request("POST", "Origin: https://untrusted.invalid\r\n", list),
        (403, None)
    );
    assert_eq!(
        ep.request("POST", "Host: attacker.invalid\r\n", list),
        (403, None)
    );
    assert_eq!(
        ep.request("POST", "MCP-Protocol-Version: unknown\r\n", list),
        (400, None)
    );
    assert_eq!(ep.request("GET", "", ""), (405, None));
    let chunked = |body: &str, suffix: &str, extra: &str| {
        format!(
            "POST /mcp HTTP/1.1\r\nHost: {}\r\nAccept: application/json, text/event-stream\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n{extra}\r\n{:x}\r\n{body}\r\n0\r\n{suffix}",
            ep.1,
            body.len()
        )
    };
    assert_eq!(ep.raw(&chunked(list, "\r\n", "")).0, 200);
    assert_eq!(ep.raw(&chunked(list, "X-Test: trailer\r\n\r\n", "")).0, 200);
    assert_eq!(
        ep.raw(&chunked(list, "\r\n", "Content-Length: 1\r\n")).0,
        400
    );
    assert_eq!(ep.raw(&chunked(&"a".repeat(16_385), "\r\n", "")).0, 413);
    ep.0.stdin.take();
    for _ in 0..100 {
        if let Some(code) = ep.0.try_wait().unwrap() {
            assert!(code.success());
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("managed child survived parent pipe close");
}
