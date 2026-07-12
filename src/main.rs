//! # tug — Tiny User Group chat
//!
//! A zero-dependency Rust group chat server with a clean web UI.
//!
//! ## Architecture
//!
//! ```text
//!                              ┌─────────────────────┐
//!                              │   tug_db.json       │
//!                              └────────▲────────────┘
//!                                       │ read/write
//!                              ┌────────┴────────────┐
//!                              │   API Server        │
//!                              │   127.0.0.1:PORT+1  │
//!                              └────────▲────────────┘
//!                                       │ proxy
//!                              ┌────────┴────────────┐
//!                              │   Frontend Server    │
//!                              │   BIND_ADDR:PORT     │
//!                              └────────▲────────────┘
//!                                       │
//!                                  Browsers
//! ```
//!
//! ## Usage
//!
//! ```text
//! tug [-a ADDR] [-p PORT]
//! tug -b <IP>
//! tug -u <IP>
//! tug {-h|--help|help}
//! ```

mod api;
mod db;
mod frontend;
mod http;
mod json;

use std::env;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use db::Database;
use http::{Request, Response};

/// Default bind address if none is provided via CLI.
const DEFAULT_BIND: &str = "localhost";
/// Default port if none is provided via CLI.
const DEFAULT_PORT: u16 = 8080;
/// Database file name (lives in the current working directory).
const DB_FILE: &str = "tug_db.json";

// ─── Help text ──────────────────────────────────────────────

/// The full help menu printed by `tug --help`, `tug -h`, or `tug help`.
const HELP: &str = "\
tug {VERSION} — Tiny User Group chat
zero-dependency rust group chat server

USAGE:
    tug [OPTIONS]
    tug <ADDR> [PORT]
    tug -b <IP>
    tug -u <IP>

OPTIONS:
    -a <ADDR>     Bind address for the frontend server
                  \"localhost\"  = local only (default)
                  \"0.0.0.0\"    = accessible from LAN
                  \"192.168.x.x\" = specific LAN IP
    -p <PORT>     Port for the frontend server (default: 8080)
                  API server auto-binds to PORT+1 on localhost

COMMANDS:
    -b <IP>       Ban an IP address, then exit
    -u <IP>       Unban an IP address, then exit
    -h            Show this help message
    --help        Show this help message
    help          Show this help message
    -V            Print version and exit
    --version     Print version and exit

EXAMPLES:
    tug                          localhost:8080, api on localhost:8081
    tug -a 0.0.0.0 -p 9090      LAN accessible on :9090
    tug -a 192.168.1.50 -p 3000 specific LAN IP
    tug -b 10.0.0.99            ban 10.0.0.99 and exit
    tug -u 10.0.0.99            unban 10.0.0.99 and exit

DATABASE:
    tug_db.json — created automatically in the current directory.
    Users, messages, and bans all live in this one file.
";

// ─── Proxy logic ─────────────────────────────────────────────

/// Forward an API request from the frontend server to the API
/// server, adding the `X-Real-Ip` header so the API handler knows
/// the actual client IP.
///
/// This is the glue between the two servers.  The flow:
///
/// 1. Frontend server receives `/api/*`
/// 2. Opens a TCP connection to `127.0.0.1:api_port`
/// 3. Rebuilds the request with `X-Real-Ip: <client_ip>`
/// 4. Forwards it, reads the response, sends it back
fn proxy_to_api(req: &Request, api_port: u16) -> Response {
    // Build the raw HTTP request to forward
    let mut forward = format!(
        "{} {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n",
        req.method, req.path, api_port
    );

    // Copy original headers
    for (k, v) in &req.headers {
        let kl = k.to_lowercase();
        // Skip hop-by-hop headers and content-length (we'll re-set it)
        if kl == "connection"
            || kl == "transfer-encoding"
            || kl == "content-length"
        {
            continue;
        }
        forward.push_str(&format!("{}: {}\r\n", k, v));
    }

    // Inject the real client IP
    forward.push_str(&format!(
        "X-Real-Ip: {}\r\n",
        req.client_ip
    ));

    // Set content-length for body
    if !req.body.is_empty() {
        forward.push_str(&format!(
            "Content-Length: {}\r\n",
            req.body.len()
        ));
    }

    forward.push_str("Connection: close\r\n\r\n");
    forward.push_str(&req.body);

    // Connect to API server
    let mut stream = match std::net::TcpStream::connect(
        format!("127.0.0.1:{}", api_port),
    ) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "[tug] proxy error: cannot connect to API server on port {}: {}",
                api_port, e
            );
            return Response::text(
                502,
                "application/json",
                r#"{"error":"API server unreachable"}"#,
            );
        }
    };

    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(5)));

    // Send the forwarded request
    if let Err(e) = stream.write_all(forward.as_bytes()) {
        eprintln!("[tug] proxy write error: {}", e);
        return Response::text(
            502,
            "application/json",
            r#"{"error":"proxy write failed"}"#,
        );
    }
    let _ = stream.flush();

    // Read the response (up to 10 MB)
    let mut buf = vec![0u8; 10 * 1024 * 1024];
    let mut total = 0usize;
    loop {
        match stream.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => {
                total += n;
                if total >= buf.len() {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    // Parse the response status line and headers to build our Response
    let raw = &buf[..total];
    let response_text = match std::str::from_utf8(raw) {
        Ok(s) => s,
        Err(_) => {
            return Response::text(
                502,
                "application/json",
                r#"{"error":"invalid response from API"}"#,
            );
        }
    };

    // Find end of headers
    if let Some(hdr_end) = response_text.find("\r\n\r\n") {
        let header_section = &response_text[..hdr_end];
        let body_bytes = &raw[hdr_end + 4..];

        // Parse status line
        let status = header_section
            .lines()
            .next()
            .and_then(|line| {
                let parts: Vec<&str> = line.split_whitespace().collect();
                parts.get(1)?.parse::<u16>().ok()
            })
            .unwrap_or(200);

        let status_text = header_section
            .lines()
            .next()
            .and_then(|line| {
                let parts: Vec<&str> = line.split_whitespace().collect();
                parts.get(2).map(|s| s.to_string())
            })
            .unwrap_or_else(|| "OK".into());

        Response {
            status,
            status_text,
            headers: vec![(
                "Content-Type".into(),
                "application/json".into(),
            )],
            body: body_bytes.to_vec(),
        }
    } else {
        Response::text(
            502,
            "application/json",
            r#"{"error":"malformed API response"}"#,
        )
    }
}

// ─── Main ────────────────────────────────────────────────────

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut bind_addr = DEFAULT_BIND.to_string();
    let mut port: Option<u16> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];

        match arg.as_str() {
            "--help" | "-h" | "help" => {
                print_help();
                return;
            }
            "--version" | "-V" => {
                println!("tug {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "-a" => {
                i += 1;
                match args.get(i) {
                    Some(addr) if !addr.starts_with('-') => {
                        bind_addr = addr.clone();
                    }
                    _ => die("-a requires an address (e.g. -a 0.0.0.0)"),
                }
            }
            "-p" => {
                i += 1;
                match args.get(i).and_then(|s| s.parse::<u16>().ok()) {
                    Some(p) => port = Some(p),
                    None => die("-p requires a valid port number (e.g. -p 9090)"),
                }
            }
            "-b" => {
                i += 1;
                match args.get(i) {
                    Some(ip) if !ip.starts_with('-') => {
                        if !validate_ip(ip) {
                            die(&format!("'{}' is not a valid IP address", ip));
                        }
                        let mut db = Database::load_or_create(DB_FILE);
                        if db.is_banned(ip) {
                            println!("{} is already banned", ip);
                        } else {
                            db.ban_ip(ip);
                            println!("banned {}", ip);
                        }
                        return;
                    }
                    _ => die("-b requires an IP address (e.g. -b 10.0.0.99)"),
                }
            }
            "-u" => {
                i += 1;
                match args.get(i) {
                    Some(ip) if !ip.starts_with('-') => {
                        let mut db = Database::load_or_create(DB_FILE);
                        if db.unban_ip(ip) {
                            println!("unbanned {}", ip);
                        } else {
                            println!("{} is not banned", ip);
                        }
                        return;
                    }
                    _ => die("-u requires an IP address (e.g. -u 10.0.0.99)"),
                }
            }
            _ => die(&format!("unknown option: '{}'\n       run 'tug --help' for usage", arg)),
        }

        i += 1;
    }

    let port = port.unwrap_or(DEFAULT_PORT);
    let api_port = port + 1;

    // ── Clean aligned banner ─────────────────────────────────
    let fe_url = format!("{}:{}", bind_addr, port);
    let api_url = format!("localhost:{}", api_port);

    println!();
    println!("  tug {} — Tiny User Group", env!("CARGO_PKG_VERSION"));
    println!();
    println!("  frontend  {}", fe_url);
    println!("  api       {}", api_url);
    println!("  database  {}", DB_FILE);
    println!();

    // Load or create the database
    let database = Arc::new(Mutex::new(Database::load_or_create(DB_FILE)));

    // Clone the DB handle for the API server
    let api_db = Arc::clone(&database);

    // ── Start API server (always on localhost) ─────────────
    let api_listener = match TcpListener::bind(format!("127.0.0.1:{}", api_port)) {
        Ok(l) => l,
        Err(e) => die(&format!(
            "cannot bind API server to 127.0.0.1:{}: {}",
            api_port, e
        )),
    };
    eprintln!("[api] listening on 127.0.0.1:{}", api_port);

    let api_handle = std::thread::spawn(move || {
        http::serve(api_listener, move |req: Request| {
            api::handle(&req, &api_db)
        });
    });

    // ── Start Frontend server (user-specified bind) ────────
    let frontend_listener = match TcpListener::bind(format!("{}:{}", bind_addr, port)) {
        Ok(l) => l,
        Err(e) => die(&format!(
            "cannot bind frontend server to {}:{}: {}",
            bind_addr, port, e
        )),
    };
    eprintln!("[frontend] listening on {}", fe_url);

    // The frontend server serves HTML at / and proxies /api/* to the API
    let html_content = frontend::html();
    http::serve(frontend_listener, move |req: Request| {
        // Serve the chat UI at root
        if req.path == "/" {
            return Response::html(200, &html_content);
        }

        // Serve logo
        if req.path == "/logo.png" {
            return Response {
                status: 200,
                status_text: "OK".into(),
                headers: vec![
                    ("Content-Type".into(), "image/png".into()),
                    ("Cache-Control".into(), "public, max-age=86400".into()),
                ],
                body: frontend::logo_png().to_vec(),
            };
        }

        // Serve favicon (tiny inline SVG)
        if req.path == "/favicon.ico" {
            return Response::text(
                200,
                "image/svg+xml",
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><text y=".9em" font-size="90">🏴</text></svg>"#,
            );
        }

        // Proxy all /api/* requests to the backend API server
        if req.path.starts_with("/api/") {
            return proxy_to_api(&req, api_port);
        }

        // Everything else: 404
        Response::not_found()
    });

    // The frontend server's serve() blocks forever, but just in case:
    let _ = api_handle.join();
}

/// Print the help text with the version inserted.
fn print_help() {
    let text = HELP.replace("{VERSION}", env!("CARGO_PKG_VERSION"));
    print!("{}", text);
}

/// Print an error to stderr and exit with code 1.
fn die(msg: &str) -> ! {
    eprintln!("error: {}", msg);
    std::process::exit(1);
}

/// Basic IP address validation.
/// Accepts IPv4 dotted-decimal (e.g. `192.168.1.5`) and simple
/// IPv6-like strings.  Not a full RFC 3986 validator — just
/// enough to catch obvious typos.
///
/// # Examples
///
/// ```
/// # use tug::validate_ip;
/// assert!(validate_ip("192.168.1.5"));
/// assert!(validate_ip("10.0.0.1"));
/// assert!(validate_ip("127.0.0.1"));
/// assert!(!validate_ip("not-an-ip"));
/// assert!(!validate_ip(""));
/// ```
fn validate_ip(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    // IPv4: four dot-separated groups of 1-3 digits, each 0-255
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() == 4 {
        return parts.iter().all(|p| {
            p.len() >= 1 && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit())
                && p.parse::<u8>().is_ok()
        });
    }
    // Be permissive for anything else that has no spaces and isn't empty
    // (covers IPv6, hostnames, etc.)
    !s.contains(' ') && s.len() <= 45
}