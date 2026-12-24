//! Local Streamable HTTP, stateless JSON responses; no SSE stream or session IDs.
//! https://modelcontextprotocol.io/specification/2025-11-25/basic/transports
use super::{CURRENT, FRAME, OLDER, Phase, REPLY, Server, err};
use serde_json::Value;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::time::{Duration, Instant};

const HEADER_LIMIT: usize = 8192;
const TIMEOUT: Duration = Duration::from_secs(3);

pub(super) fn run(port: u16, mut server: Server) -> io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let port = listener.local_addr()?.port();
    println!("MCP_HTTP_READY http://127.0.0.1:{port}/mcp");
    io::stdout().flush()?;
    let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    for stream in listener.incoming() {
        match stream {
            Ok(mut stream) => {
                let _ = handle(&mut stream, &hosts, &mut server);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn reply(s: &mut TcpStream, status: &str, headers: &str, body: &[u8]) -> io::Result<()> {
    s.set_write_timeout(Some(TIMEOUT))?;
    // Send the complete response as one framed buffer. Early rejection
    // (bad Host, oversized chunk, etc.) may leave request bytes unread.
    // Closing a TCP socket with unread bytes can reset it before the peer
    // receives even the header. Half-close our write side first and drain
    // rejected requests with strict time/byte bounds.
    let mut response = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Length: {}\r\n{headers}\r\n",
        body.len()
    ).into_bytes();
    response.extend_from_slice(body);
    s.write_all(&response)?;
    s.shutdown(Shutdown::Write)?;
    if status.starts_with('4') {
        let deadline = Instant::now() + Duration::from_millis(100);
        let mut drained = 0;
        let mut buf = [0; 4096];
        while drained < 64 * 1024 {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            s.set_read_timeout(Some(left))?;
            match s.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => drained += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    }
    Ok(())
}

fn handle(s: &mut TcpStream, hosts: &[String], server: &mut Server) -> io::Result<()> {
    let deadline = Instant::now() + TIMEOUT;
    let read = |s: &mut TcpStream, buf: &mut [u8]| {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        s.set_read_timeout(Some(left))?;
        s.read(buf)
    };
    let mut bytes = Vec::new();
    let mut chunk = [0; 2048];
    let head = loop {
        let n = read(s, &mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        bytes.extend_from_slice(&chunk[..n]);
        if let Some(i) = bytes.windows(4).position(|w| w == b"\r\n\r\n")
            && i + 4 <= HEADER_LIMIT
        {
            break i + 4;
        }
        if bytes.len() >= HEADER_LIMIT {
            return reply(s, "431 Request Header Fields Too Large", "", b"");
        }
    };

    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut req = httparse::Request::new(&mut headers);
    if req.parse(&bytes[..head]) != Ok(httparse::Status::Complete(head)) {
        return reply(s, "400 Bad Request", "", b"");
    }
    let one = |name: &str| -> Result<Option<&str>, ()> {
        let mut matches = req
            .headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case(name));
        let v = matches
            .next()
            .map(|h| std::str::from_utf8(h.value).map(str::trim).map_err(|_| ()))
            .transpose()?;
        if matches.next().is_some() {
            return Err(());
        }
        Ok(v)
    };
    let origin_ok = match one("origin") {
        Ok(None) => true,
        Ok(Some(v)) => v
            .strip_prefix("http://")
            .is_some_and(|host| hosts.iter().any(|h| h == host)),
        Err(()) => false,
    };
    if !matches!(one("host"), Ok(Some(v)) if hosts.iter().any(|h| h == v)) || !origin_ok {
        return reply(s, "403 Forbidden", "", b"");
    }
    if req.path != Some("/mcp") {
        return reply(s, "404 Not Found", "", b"");
    }
    if req.method != Some("POST") {
        return reply(s, "405 Method Not Allowed", "Allow: POST\r\n", b"");
    }
    if !matches!(
        one("mcp-protocol-version"),
        Ok(None) | Ok(Some(CURRENT | OLDER))
    ) {
        return reply(s, "400 Bad Request", "", b"");
    }
    if !matches!(one("content-type"), Ok(Some(v)) if v.split(';').next().is_some_and(|p| p.trim().eq_ignore_ascii_case("application/json")))
    {
        return reply(s, "415 Unsupported Media Type", "", b"");
    }
    if !matches!(one("accept"), Ok(Some(v)) if v.split(',').any(|p| matches!(p.split(';').next().unwrap_or("").trim(), "application/json" | "*/*" | "application/*")))
    {
        return reply(s, "406 Not Acceptable", "", b"");
    }
    let body_mode = match (one("transfer-encoding"), one("content-length")) {
        (Ok(Some(t)), Ok(None)) if t.eq_ignore_ascii_case("chunked") => None,
        (Ok(None), Ok(Some(v))) if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => {
            match v.parse::<usize>() {
                Ok(n) if n <= FRAME => Some(n),
                _ => return reply(s, "413 Content Too Large", "", b""),
            }
        }
        (Ok(None), Ok(None)) => return reply(s, "411 Length Required", "", b""),
        _ => return reply(s, "400 Bad Request", "", b""),
    };
    let body = if let Some(n) = body_mode {
        if bytes.len() > head + n {
            return reply(s, "400 Bad Request", "", b"");
        }
        while bytes.len() < head + n {
            let remaining = (head + n - bytes.len()).min(chunk.len());
            let got = read(s, &mut chunk[..remaining])?;
            if got == 0 {
                return reply(s, "400 Bad Request", "", b"");
            }
            bytes.extend_from_slice(&chunk[..got]);
        }
        bytes.split_off(head)
    } else {
        let mut wire = bytes.split_off(head);
        let mut body = Vec::new();
        let mut at = 0;
        let mut count = 0;
        loop {
            if wire.len() > FRAME + HEADER_LIMIT || count > 256 {
                return reply(s, "413 Content Too Large", "", b"");
            }
            match httparse::parse_chunk_size(&wire[at..]) {
                Ok(httparse::Status::Complete((digits, n))) => {
                    let Ok(n) = usize::try_from(n) else {
                        return reply(s, "413 Content Too Large", "", b"");
                    };
                    if n > FRAME - body.len() {
                        return reply(s, "413 Content Too Large", "", b"");
                    }
                    if n == 0 {
                        let after = &wire[at + digits..];
                        if after.starts_with(b"\r\n") {
                            if after.len() != 2 {
                                return reply(s, "400 Bad Request", "", b"");
                            }
                            break;
                        }
                        // Accept well-formed trailers without using their values.
                        let mut trailers = [httparse::EMPTY_HEADER; 16];
                        match httparse::parse_headers(after, &mut trailers) {
                            Ok(httparse::Status::Complete((end, _))) if end == after.len() => break,
                            Ok(httparse::Status::Partial) => {}
                            _ => return reply(s, "400 Bad Request", "", b""),
                        }
                    } else if at + digits + n + 2 <= wire.len() {
                        let end = at + digits + n;
                        if &wire[end..end + 2] != b"\r\n" {
                            return reply(s, "400 Bad Request", "", b"");
                        }
                        body.extend_from_slice(&wire[at + digits..end]);
                        at = end + 2;
                        count += 1;
                        continue;
                    }
                }
                Ok(httparse::Status::Partial) => {}
                Err(_) => return reply(s, "400 Bad Request", "", b""),
            }
            let got = read(s, &mut chunk)?;
            if got == 0 {
                return reply(s, "400 Bad Request", "", b"");
            }
            wire.extend_from_slice(&chunk[..got]);
        }
        body
    };
    let result = match builds::strict_json::parse(&body) {
        Ok(v) => {
            if v.get("method").is_none()
                && v["jsonrpc"] == "2.0"
                && (v.get("result").is_some() || v.get("error").is_some())
                && v.get("id").is_some()
            {
                return reply(s, "202 Accepted", "", b"");
            }
            server.phase = if v["method"] == "initialize" {
                Phase::Fresh
            } else {
                Phase::Ready
            };
            server.receive(v)
        }
        Err(_) => Some(err(Value::Null, -32700, "Parse error.")),
    };
    let Some(mut out) = result else {
        return reply(s, "202 Accepted", "", b"");
    };
    let mut payload = out.to_string();
    if payload.len() > REPLY {
        payload = err(out["id"].take(), -32000, "Response exceeds 128 KiB.").to_string();
    }
    reply(
        s,
        "200 OK",
        "Content-Type: application/json\r\n",
        payload.as_bytes(),
    )
}
