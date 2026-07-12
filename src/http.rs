//! # http — Minimal HTTP/1.1 server built on raw TCP
//!
//! No async runtime, no hyper, no actix — just `std::net::TcpListener`
//! and hand-rolled request parsing / response formatting.
//!
//! ## Architecture
//!
//! ```text
//!   Client (browser)
//!       │  TCP
//!       ▼
//!   ┌─────────────────┐
//!   │  TcpListener     │  accept() in a loop
//!   │  spawn_thread ──►│  per-connection thread
//!   └─────────────────┘
//!       │
//!       ▼
//!   parse_request(&str) → Request
//!       │
//!       ▼
//!   handler(Request) → Response      ← you provide this
//!       │
//!       ▼
//!   format_response(&Response) → String → write to socket
//! ```
//!
//! ## Request parsing
//!
//! * Reads the full HTTP request from the TCP stream using
//!   `Content-Length` (or 0 for GET/DELETE).
//! * Headers are stored as a `Vec<(String, String)>`.
//!
//! ## Example request object
//!
//! ```text
//! Request {
//!     method: "POST",
//!     path: "/api/messages",
//!     query: "",
//!     headers: [
//!         ("Content-Type", "application/json"),
//!         ("Content-Length", "32"),
//!         ("X-Real-Ip", "192.168.1.5"),
//!     ],
//!     body: r#"{"text": "hello tug!"}"#,
//!     client_ip: "192.168.1.5",
//! }
//! ```

use std::io::{Read, Write};
use std::net::TcpListener;

// ─── Request ───────────────────────────────────────────────────────────

/// A parsed HTTP request.
///
/// # Fields
///
/// | Field | Description |
/// |-------|-------------|
/// | `method` | HTTP method: GET, POST, DELETE, etc. |
/// | `path` | URL path **without** query string (e.g. `/api/messages`) |
/// | `query` | Query string (e.g. `after=42`) or empty string |
/// | `headers` | Raw header name-value pairs |
/// | `body` | Request body as a string (empty for GET/DELETE) |
/// | `client_ip` | IP address of the connecting client |
#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub client_ip: String,
}

impl Request {
    /// Get a header value by name (case-insensitive).
    /// Returns an empty string if the header is not present.
    ///
    /// # Example
    /// ```
    /// # use tug::http::Request;
    /// let mut r = Request::mock("POST", "/test", "");
    /// r.headers.push(("Content-Type".into(), "application/json".into()));
    /// assert_eq!(r.header("content-type"), "application/json");
    /// ```
    pub fn header(&self, name: &str) -> String {
        let lower = name.to_lowercase();
        for (k, v) in &self.headers {
            if k.to_lowercase() == lower {
                return v.clone();
            }
        }
        String::new()
    }

    /// Convenience constructor for testing.
    #[cfg(test)]
    pub fn mock(method: &str, path: &str, body: &str) -> Self {
        Request {
            method: method.into(),
            path: path.into(),
            query: String::new(),
            headers: Vec::new(),
            body: body.into(),
            client_ip: "127.0.0.1".into(),
        }
    }
}

// ─── Response ──────────────────────────────────────────────────────────

/// An HTTP response to send back to the client.
///
/// # Example
///
/// ```ignore
/// use tug::http::Response;
///
/// let resp = Response::json(200, r#"{"ok": true}"#);
/// // Status: 200, Content-Type: application/json
/// ```
#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// Create a response with a string body.
    pub fn text(status: u16, content_type: &str, body: &str) -> Self {
        let status_text = status_text(status);
        Response {
            status,
            status_text,
            headers: vec![
                ("Content-Type".into(), content_type.into()),
                (
                    "Content-Length".into(),
                    body.len().to_string(),
                ),
            ],
            body: body.as_bytes().to_vec(),
        }
    }

    /// Create a JSON response (200 OK by default).
    ///
    /// # Example
    ///
    /// ```ignore
    /// let resp = Response::json(200, r#"{"users": []}"#);
    /// ```
    pub fn json(status: u16, body: &str) -> Self {
        Self::text(status, "application/json", body)
    }

    /// Create an HTML response.
    pub fn html(status: u16, body: &str) -> Self {
        Self::text(status, "text/html; charset=utf-8", body)
    }

    /// Create a simple 404 response.
    pub fn not_found() -> Self {
        Self::text(404, "text/plain", "404 Not Found")
    }

    /// Create a 403 Forbidden response.
    pub fn forbidden(msg: &str) -> Self {
        Self::text(403, "application/json", msg)
    }

    /// Create a 400 Bad Request response.
    pub fn bad_request(msg: &str) -> Self {
        Self::text(400, "application/json", msg)
    }

    /// Serialize this response into a raw HTTP/1.1 byte string.
    pub fn format(&self) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {} {}\r\n",
            self.status, self.status_text
        );
        for (k, v) in &self.headers {
            out.push_str(&format!("{}: {}\r\n", k, v));
        }
        // Ensure Connection: close for simplicity
        if self.header("Connection").is_empty() {
            out.push_str("Connection: close\r\n");
        }
        out.push_str("\r\n");
        let mut bytes = out.into_bytes();
        bytes.extend_from_slice(&self.body);
        bytes
    }

    fn header(&self, name: &str) -> String {
        let lower = name.to_lowercase();
        for (k, v) in &self.headers {
            if k.to_lowercase() == lower {
                return v.clone();
            }
        }
        String::new()
    }
}

/// Map status codes to their reason phrases.
fn status_text(code: u16) -> String {
    match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        _ => "Unknown",
    }
    .into()
}

// ─── Request parsing ───────────────────────────────────────────────────

/// Parse a raw HTTP request bytes into a `Request`.
///
/// Handles:
/// * Request line: `METHOD /path?query HTTP/1.1\r\n`
/// * Headers: `Key: Value\r\n`
/// * Body: reads `Content-Length` bytes after the blank line
///
/// # Example
///
/// ```ignore
/// let raw = "GET /api/users HTTP/1.1\r\nHost: localhost\r\n\r\n";
/// let req = parse_request(raw.as_bytes(), "127.0.0.1");
/// assert_eq!(req.method, "GET");
/// assert_eq!(req.path, "/api/users");
/// ```
pub fn parse_request(raw: &[u8], client_ip: &str) -> Option<Request> {
    let text = std::str::from_utf8(raw).ok()?;

    // Split headers and body at the first \r\n\r\n
    let parts: Vec<&str> = text.splitn(2, "\r\n\r\n").collect();
    let header_section = parts.get(0)?;
    let body = parts.get(1).unwrap_or(&"");

    // Parse the request line
    let mut lines = header_section.lines();
    let request_line = lines.next()?;
    let mut rl_parts = request_line.split_whitespace();
    let method = rl_parts.next()?.to_string();
    let full_path = rl_parts.next()?.to_string();

    // Split path and query
    let (path, query) = if let Some(qpos) = full_path.find('?') {
        (full_path[..qpos].to_string(), full_path[qpos + 1..].to_string())
    } else {
        (full_path, String::new())
    };

    // Parse headers
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some(colon) = line.find(':') {
            let name = line[..colon].trim().to_string();
            let value = line[colon + 1..].trim().to_string();
            headers.push((name, value));
        }
    }

    Some(Request {
        method,
        path,
        query,
        headers,
        body: body.to_string(),
        client_ip: client_ip.to_string(),
    })
}

// ─── Server ────────────────────────────────────────────────────────────

/// Start an HTTP server on the given `TcpListener`.
///
/// Each incoming connection is handled in a **new OS thread**.
/// The `handler` closure receives the parsed `Request` and must
/// return a `Response`.
///
/// # Thread model
///
/// ```text
///   main thread
///       │
///       ├─► accept() blocks
///       │       │
///       │       ▼  (new TCP stream)
///       │   std::thread::spawn ──► handler(Request) → Response → write
///       │
///       ├─► accept() blocks again ...
/// ```
///
/// # Example
///
/// ```ignore
/// use std::net::TcpListener;
/// use tug::http::{self, Response};
///
/// let listener = TcpListener::bind("127.0.0.1:3000").unwrap();
/// http::serve(listener, |_req| {
///     Response::html(200, "<h1>Hello</h1>")
/// });
/// ```
pub fn serve<F>(listener: TcpListener, handler: F)
where
    F: Fn(Request) -> Response + Send + Sync + 'static + Clone,
{
    for stream in listener.incoming() {
        match stream {
            Ok(mut stream) => {
                let client_ip = stream
                    .peer_addr()
                    .map(|a| a.ip().to_string())
                    .unwrap_or_else(|_| "unknown".into());

                let h = handler.clone();
                std::thread::spawn(move || {
                    // Read the request with a 64 KB buffer
                    let mut buf = [0u8; 65536];
                    let mut total_read = 0usize;
                    let mut request_complete = false;

                    // Read in chunks until we find \r\n\r\n and have the full body
                    loop {
                        match stream.read(&mut buf[total_read..]) {
                            Ok(0) => break, // connection closed
                            Ok(n) => {
                                total_read += n;
                                // Check if we have the complete header section
                                if let Ok(text) =
                                    std::str::from_utf8(&buf[..total_read])
                                {
                                    if text.contains("\r\n\r\n") {
                                        // Check Content-Length
                                        let header_end = text
                                            .find("\r\n\r\n")
                                            .unwrap()
                                            + 4;
                                        let header_part = &text[..header_end];
                                        let content_length: usize = header_part
                                            .lines()
                                            .find(|l| {
                                                l.to_lowercase()
                                                    .starts_with("content-length:")
                                            })
                                            .and_then(|l| {
                                                l.split(':')
                                                    .nth(1)?
                                                    .trim()
                                                    .parse()
                                                    .ok()
                                            })
                                            .unwrap_or(0);
                                        let body_received =
                                            total_read - header_end;
                                        if body_received >= content_length {
                                            request_complete = true;
                                            break;
                                        }
                                    }
                                }
                                if total_read >= buf.len() {
                                    break; // buffer full
                                }
                            }
                            Err(_) => break,
                        }
                    }

                    if !request_complete {
                        let _ = stream.write_all(
                            &Response::bad_request(
                                r#"{"error":"bad request"}"#,
                            )
                            .format(),
                        );
                        return;
                    }

                    let raw = &buf[..total_read];
                    let req = match parse_request(raw, &client_ip) {
                        Some(r) => r,
                        None => {
                            let _ = stream.write_all(
                                &Response::bad_request(
                                    r#"{"error":"malformed request"}"#,
                                )
                                .format(),
                            );
                            return;
                        }
                    };

                    let resp = h(req);
                    let _ = stream.write_all(&resp.format());
                    let _ = stream.flush();
                });
            }
            Err(e) => {
                eprintln!("[tug] accept error: {}", e);
            }
        }
    }
}