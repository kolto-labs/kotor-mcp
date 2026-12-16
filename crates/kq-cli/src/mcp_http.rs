//! Streamable HTTP transport and optional Cloudflare Quick Tunnel for `kq mcp`.
//!
//! Serves MCP JSON-RPC 2.0 over HTTP on `/mcp`, plus `/healthz` and `/status`
//! (with CORS + Private Network Access headers) so browser launchpads can
//! auto-detect and probe a running local bridge without copying placeholders.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

use crate::exit;
use crate::mcp::{self, Defaults, PROTOCOL_VERSIONS};

const MAX_BODY_BYTES: usize = 1024 * 1024;
const HEADER_READ_LIMIT: usize = 64 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(30);

struct BridgeState {
    exe: PathBuf,
    defaults: Defaults,
    local_url: String,
    public_url: Mutex<Option<String>>,
    tunnel_error: Mutex<Option<String>>,
    install: Option<String>,
    token: Option<String>,
    session_seq: AtomicU64,
}

impl BridgeState {
    fn next_session_id(&self) -> String {
        let seq = self.session_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("kq-{}-{nanos}-{seq}", std::process::id())
    }
}

struct ChildGuard(Option<Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub fn run(
    defaults: Defaults,
    bind_addr: String,
    tunnel: bool,
    token: Option<String>,
) -> Result<i32> {
    let exe = std::env::current_exe().context("resolve current kq executable")?;
    let listener = TcpListener::bind(&bind_addr)
        .with_context(|| format!("bind Streamable HTTP MCP server on {bind_addr}"))?;
    let bound = listener.local_addr()?;
    let connect_host = match bound.ip() {
        ip if ip.is_unspecified() => "127.0.0.1".to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
        IpAddr::V4(v4) => v4.to_string(),
    };
    let origin = format!("http://{connect_host}:{}", bound.port());
    let local_url = format!("{origin}/mcp");

    let state = Arc::new(BridgeState {
        exe,
        defaults: defaults.clone(),
        local_url: local_url.clone(),
        public_url: Mutex::new(None),
        tunnel_error: Mutex::new(None),
        install: defaults.install.as_ref().map(|p| p.display().to_string()),
        token,
        session_seq: AtomicU64::new(0),
    });

    eprintln!("kq mcp (Streamable HTTP) listening on {local_url}");
    eprintln!("  Status endpoint: {origin}/status");
    if state.token.is_some() {
        eprintln!("  Auth:            Bearer token enabled (--token / KQ_MCP_TOKEN)");
    }

    let _tunnel_guard = if tunnel {
        let child = spawn_cloudflared(&origin, Arc::clone(&state))?;
        ChildGuard(Some(child))
    } else {
        eprintln!(
            "  Web bridge tip:  run with --tunnel for a public HTTPS URL (ChatGPT / Claude.ai)"
        );
        ChildGuard(None)
    };

    for stream in listener.incoming() {
        let stream = match stream {
            Ok(s) => s,
            Err(e) => {
                eprintln!("kq mcp: accept error: {e}");
                continue;
            }
        };
        let st = Arc::clone(&state);
        std::thread::spawn(move || {
            if let Err(e) = handle_connection(stream, &st) {
                if !is_benign_disconnect(&e) {
                    eprintln!("kq mcp: http error: {e}");
                }
            }
        });
    }

    Ok(exit::OK)
}

fn spawn_cloudflared(origin: &str, state: Arc<BridgeState>) -> Result<Child> {
    let mut child = match Command::new("cloudflared")
        .args(["tunnel", "--url", origin])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            bail!(
                "cloudflared is not installed or not on PATH.\n\
                 Install it once, or run `kq mcp --http` with ngrok, Tailscale Funnel, or OpenAI Secure MCP Tunnel:\n\
                   Windows: winget install Cloudflare.cloudflared\n\
                   macOS:   brew install cloudflared\n\
                   Linux:   https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/"
            );
        }
        Err(e) => return Err(e).context("spawn cloudflared"),
    };

    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut reader = BufReader::new(out);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                line.clear();
            }
        });
    }

    if let Some(err) = child.stderr.take() {
        let origin_owned = origin.to_string();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(err);
            let mut line = String::new();
            let mut announced = false;
            let mut tail = Vec::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                let trimmed = line.trim().to_string();
                if !trimmed.is_empty() {
                    if tail.len() >= 8 {
                        tail.remove(0);
                    }
                    tail.push(trimmed.clone());
                }
                if !announced {
                    if let Some(tunnel_origin) = extract_trycloudflare_origin(&trimmed) {
                        announced = true;
                        let mcp_url = format!("{tunnel_origin}/mcp");
                        if let Ok(mut slot) = state.public_url.lock() {
                            *slot = Some(mcp_url.clone());
                        }
                        if let Ok(mut err_slot) = state.tunnel_error.lock() {
                            *err_slot = None;
                        }
                        eprintln!();
                        eprintln!("=== kq Quick Tunnel ready ===");
                        eprintln!("  Public MCP URL:  {mcp_url}");
                        eprintln!("  Claude.ai Web:   https://claude.ai/settings/connectors?modal=add-custom-connector");
                        eprintln!("  ChatGPT Web:     https://chatgpt.com/#settings/Connectors (Developer Mode -> Add custom MCP server)");
                        eprintln!("  Launchpad page:  Auto-detects via {origin_owned}/status");
                        eprintln!();
                    }
                }
                line.clear();
            }
            if !announced {
                let msg = if tail.is_empty() {
                    "cloudflared exited before opening a tunnel".to_string()
                } else {
                    format!(
                        "cloudflared exited before opening a tunnel: {}",
                        tail.join(" | ")
                    )
                };
                if let Ok(mut err_slot) = state.tunnel_error.lock() {
                    *err_slot = Some(msg.clone());
                }
                eprintln!("kq mcp: {msg}");
            }
        });
    }

    Ok(child)
}

pub(crate) fn extract_trycloudflare_origin(line: &str) -> Option<String> {
    let start = line.find("https://")?;
    let rest = &line[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ']' | '>' | '|'))
        .unwrap_or(rest.len());
    let candidate = rest[..end].trim_end_matches('/');
    let host = candidate.strip_prefix("https://")?;
    let host_only = host.split('/').next().unwrap_or(host);
    if host_only.ends_with(".trycloudflare.com") && host_only.len() > ".trycloudflare.com".len() {
        Some(format!("https://{host_only}"))
    } else {
        None
    }
}

fn is_benign_disconnect(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        c.downcast_ref::<io::Error>().is_some_and(|io| {
            matches!(
                io.kind(),
                io::ErrorKind::UnexpectedEof
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::BrokenPipe
                    | io::ErrorKind::TimedOut
                    | io::ErrorKind::WouldBlock
            )
        })
    })
}

struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

enum ReadRequestError {
    Empty,
    BadRequest(String),
    PayloadTooLarge,
    Io(io::Error),
}

fn handle_connection(mut stream: TcpStream, state: &BridgeState) -> Result<()> {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let req = match read_http_request(&mut stream) {
        Ok(r) => r,
        Err(ReadRequestError::Empty) => return Ok(()),
        Err(ReadRequestError::BadRequest(msg)) => {
            return write_json_response(
                &mut stream,
                400,
                "Bad Request",
                &[],
                &json!({ "error": msg }),
            );
        }
        Err(ReadRequestError::PayloadTooLarge) => {
            return write_json_response(
                &mut stream,
                413,
                "Payload Too Large",
                &[],
                &json!({ "error": "request body exceeds 1 MiB limit" }),
            );
        }
        Err(ReadRequestError::Io(e)) => return Err(e.into()),
    };

    route_request(&mut stream, req, state)
}

fn read_http_request(stream: &mut TcpStream) -> std::result::Result<HttpRequest, ReadRequestError> {
    let mut raw_head = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match stream.read(&mut byte) {
            Ok(0) => {
                if raw_head.is_empty() {
                    return Err(ReadRequestError::Empty);
                }
                return Err(ReadRequestError::BadRequest(
                    "incomplete HTTP headers".into(),
                ));
            }
            Ok(_) => {
                raw_head.push(byte[0]);
                if raw_head.ends_with(b"\r\n\r\n") || raw_head.ends_with(b"\n\n") {
                    break;
                }
                if raw_head.len() > HEADER_READ_LIMIT {
                    return Err(ReadRequestError::BadRequest(
                        "HTTP headers too large".into(),
                    ));
                }
            }
            Err(e) => return Err(ReadRequestError::Io(e)),
        }
    }

    let head_str = std::str::from_utf8(&raw_head)
        .map_err(|_| ReadRequestError::BadRequest("non-UTF-8 HTTP headers".into()))?;
    let mut lines = head_str.lines();
    let request_line = lines
        .next()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .ok_or_else(|| ReadRequestError::BadRequest("missing HTTP request line".into()))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| ReadRequestError::BadRequest("missing HTTP method".into()))?
        .to_ascii_uppercase();
    let raw_target = parts
        .next()
        .ok_or_else(|| ReadRequestError::BadRequest("missing HTTP target".into()))?;
    let path = raw_target
        .split('?')
        .next()
        .unwrap_or(raw_target)
        .to_string();

    let mut headers = HashMap::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    if headers
        .get("expect")
        .is_some_and(|v| v.eq_ignore_ascii_case("100-continue"))
    {
        stream
            .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
            .map_err(ReadRequestError::Io)?;
        stream.flush().map_err(ReadRequestError::Io)?;
    }

    let body = if headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        read_chunked_body(stream)?
    } else if let Some(len_str) = headers.get("content-length") {
        let len: usize = len_str
            .parse()
            .map_err(|_| ReadRequestError::BadRequest("invalid Content-Length".into()))?;
        if len > MAX_BODY_BYTES {
            return Err(ReadRequestError::PayloadTooLarge);
        }
        let mut buf = vec![0u8; len];
        stream.read_exact(&mut buf).map_err(ReadRequestError::Io)?;
        buf
    } else {
        Vec::new()
    };

    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

fn read_chunked_body(stream: &mut TcpStream) -> std::result::Result<Vec<u8>, ReadRequestError> {
    let mut body = Vec::new();
    loop {
        let size_line = read_crlf_line(stream)?;
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_hex, 16)
            .map_err(|_| ReadRequestError::BadRequest("invalid chunk size".into()))?;
        if size == 0 {
            // Drain trailing headers until empty line.
            while !read_crlf_line(stream)?.is_empty() {}
            return Ok(body);
        }
        if body.len().saturating_add(size) > MAX_BODY_BYTES {
            return Err(ReadRequestError::PayloadTooLarge);
        }
        let mut chunk = vec![0u8; size];
        stream
            .read_exact(&mut chunk)
            .map_err(ReadRequestError::Io)?;
        body.extend_from_slice(&chunk);
        let mut crlf = [0u8; 2];
        stream.read_exact(&mut crlf).map_err(ReadRequestError::Io)?;
        if &crlf != b"\r\n" {
            return Err(ReadRequestError::BadRequest(
                "malformed chunk terminator".into(),
            ));
        }
    }
}

fn read_crlf_line(stream: &mut TcpStream) -> std::result::Result<String, ReadRequestError> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte).map_err(ReadRequestError::Io)?;
        line.push(byte[0]);
        if line.ends_with(b"\r\n") {
            line.truncate(line.len() - 2);
            return String::from_utf8(line)
                .map_err(|_| ReadRequestError::BadRequest("invalid UTF-8 in chunk header".into()));
        }
        if line.len() > 4096 {
            return Err(ReadRequestError::BadRequest("chunk line too long".into()));
        }
    }
}

fn route_request(stream: &mut TcpStream, req: HttpRequest, state: &BridgeState) -> Result<()> {
    if req.method == "OPTIONS" {
        return write_raw_response(stream, 204, "No Content", &[], None, b"");
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") | ("GET", "/healthz") => {
            let tool_count = mcp::tool_definitions_for(state.defaults.writes).len();
            write_json_response(
                stream,
                200,
                "OK",
                &[],
                &json!({
                    "ok": true,
                    "server": "kq",
                    "version": env!("CARGO_PKG_VERSION"),
                    "mcp": "/mcp",
                    "readOnly": !state.defaults.writes,
                    "tools": tool_count,
                }),
            )
        }
        ("GET", "/status") => {
            let public_url = state.public_url.lock().ok().and_then(|g| g.clone());
            let tunnel_error = state.tunnel_error.lock().ok().and_then(|g| g.clone());
            let tool_count = mcp::tool_definitions_for(state.defaults.writes).len();
            write_json_response(
                stream,
                200,
                "OK",
                &[],
                &json!({
                    "ready": true,
                    "server": "kq",
                    "version": env!("CARGO_PKG_VERSION"),
                    "localUrl": state.local_url,
                    "publicUrl": public_url,
                    "tunnelError": tunnel_error,
                    "install": state.install,
                    "authRequired": state.token.is_some(),
                    "readOnly": !state.defaults.writes,
                    "tools": tool_count,
                }),
            )
        }
        ("GET", p) if p.starts_with("/.well-known/") => write_json_response(
            stream,
            404,
            "Not Found",
            &[],
            &json!({ "error": "not_found" }),
        ),
        (_, "/mcp") => handle_mcp_route(stream, &req, state),
        _ => write_json_response(
            stream,
            404,
            "Not Found",
            &[],
            &json!({ "error": "not_found" }),
        ),
    }
}

fn handle_mcp_route(stream: &mut TcpStream, req: &HttpRequest, state: &BridgeState) -> Result<()> {
    if let Some(expected) = &state.token {
        let authorized = req
            .headers
            .get("authorization")
            .and_then(|v| {
                v.strip_prefix("Bearer ")
                    .or_else(|| v.strip_prefix("bearer "))
            })
            .is_some_and(|got| got == expected);
        if !authorized {
            return write_json_response(
                stream,
                401,
                "Unauthorized",
                &[("WWW-Authenticate", "Bearer")],
                &json!({ "error": "unauthorized" }),
            );
        }
    }

    match req.method.as_str() {
        "GET" => write_json_response(
            stream,
            405,
            "Method Not Allowed",
            &[("Allow", "POST, DELETE, OPTIONS")],
            &json!({ "error": "GET SSE stream is not offered; send JSON-RPC via POST /mcp" }),
        ),
        "DELETE" => write_raw_response(stream, 204, "No Content", &[], None, b""),
        "POST" => handle_mcp_post(stream, req, state, &|argv| {
            mcp::run_kq_exe(&state.exe, argv)
        }),
        _ => write_json_response(
            stream,
            405,
            "Method Not Allowed",
            &[("Allow", "POST, DELETE, OPTIONS")],
            &json!({ "error": "method not allowed" }),
        ),
    }
}

fn handle_mcp_post(
    stream: &mut TcpStream,
    req: &HttpRequest,
    state: &BridgeState,
    exec: &dyn Fn(&[String]) -> Result<mcp::Run>,
) -> Result<()> {
    let body_text = match std::str::from_utf8(&req.body) {
        Ok(t) => t,
        Err(_) => {
            return write_json_response(
                stream,
                400,
                "Bad Request",
                &[],
                &mcp::make_error(Value::Null, -32700, "request body must be UTF-8 JSON"),
            );
        }
    };

    let payload: Value = match serde_json::from_str(body_text) {
        Ok(v) => v,
        Err(e) => {
            return write_json_response(
                stream,
                400,
                "Bad Request",
                &[],
                &mcp::make_error(Value::Null, -32700, &format!("parse error: {e}")),
            );
        }
    };

    let (items, is_batch) = match payload {
        Value::Array(arr) => {
            if arr.is_empty() {
                return write_json_response(
                    stream,
                    400,
                    "Bad Request",
                    &[],
                    &mcp::make_error(Value::Null, -32600, "empty JSON-RPC batch"),
                );
            }
            (arr, true)
        }
        other => (vec![other], false),
    };

    let mut is_initialize = false;
    let mut replies = Vec::new();
    for item in items {
        if item.get("method").and_then(Value::as_str) == Some("initialize") {
            is_initialize = true;
        }
        let line = serde_json::to_string(&item)?;
        if let Some(reply) = mcp::handle_line(&line, &state.defaults, exec) {
            replies.push(reply);
        }
    }

    if replies.is_empty() {
        return write_raw_response(stream, 202, "Accepted", &[], None, b"");
    }

    let mut extra_headers: Vec<(String, String)> = Vec::new();
    if is_initialize {
        extra_headers.push(("Mcp-Session-Id".into(), state.next_session_id()));
        let negotiated = replies
            .iter()
            .find_map(|r| r["result"]["protocolVersion"].as_str())
            .unwrap_or(PROTOCOL_VERSIONS[0]);
        extra_headers.push(("Mcp-Protocol-Version".into(), negotiated.to_string()));
    } else if let Some(sid) = req.headers.get("mcp-session-id") {
        extra_headers.push(("Mcp-Session-Id".into(), sid.clone()));
    }

    let out_value = if is_batch {
        Value::Array(replies)
    } else {
        replies.into_iter().next().unwrap()
    };
    let json_bytes = serde_json::to_vec(&out_value)?;

    let wants_sse = req.headers.get("accept").is_some_and(|a| {
        let lower = a.to_ascii_lowercase();
        lower.contains("text/event-stream")
            && !lower.contains("application/json")
            && !lower.contains("*/*")
    });

    let header_refs: Vec<(&str, &str)> = extra_headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();

    if wants_sse {
        let mut sse = Vec::with_capacity(json_bytes.len() + 32);
        sse.extend_from_slice(b"event: message\ndata: ");
        sse.extend_from_slice(&json_bytes);
        sse.extend_from_slice(b"\n\n");
        write_raw_response(
            stream,
            200,
            "OK",
            &header_refs,
            Some("text/event-stream; charset=utf-8"),
            &sse,
        )
    } else {
        write_raw_response(
            stream,
            200,
            "OK",
            &header_refs,
            Some("application/json; charset=utf-8"),
            &json_bytes,
        )
    }
}

fn write_json_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    extra_headers: &[(&str, &str)],
    value: &Value,
) -> Result<()> {
    let body = serde_json::to_vec(value)?;
    write_raw_response(
        stream,
        status,
        reason,
        extra_headers,
        Some("application/json; charset=utf-8"),
        &body,
    )
}

fn write_raw_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    extra_headers: &[(&str, &str)],
    content_type: Option<&str>,
    body: &[u8],
) -> Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         Cache-Control: no-store\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type, Accept, Mcp-Session-Id, Mcp-Protocol-Version, Authorization\r\n\
         Access-Control-Expose-Headers: Mcp-Session-Id, Mcp-Protocol-Version\r\n\
         Access-Control-Allow-Private-Network: true\r\n",
        body.len()
    );
    if let Some(ct) = content_type {
        head.push_str(&format!("Content-Type: {ct}\r\n"));
    }
    for (k, v) in extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()?;
    Ok(())
}
