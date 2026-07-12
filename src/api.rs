//! # api — REST API route handler for tug
//!
//! Every frontend action goes through the **API server** (always on
//! `127.0.0.1:<port+1>`).  The frontend server proxies `/api/*`
//! requests here, forwarding the real client IP via `X-Real-Ip`.
//!
//! ## Endpoints
//!
//! | Method | Path | Description | Request body | Response |
//! |--------|------|-------------|--------------|----------|
//! | GET | `/api/whoami` | Current user info (by IP) | — | `{"ip":"…","username":"…","banned":false}` |
//! | GET | `/api/users` | List all registered users | — | `{"192.168.1.5":"alice"}` |
//! | POST | `/api/users/register` | Set/update username | `{"username":"alice"}` | `{"ok":true,"username":"alice"}` |
//! | GET | `/api/messages` | Get messages (optionally after id) | — | `[{…}]` |
//! | POST | `/api/messages` | Send a message | `{"text":"hello!"}` | `{"ok":true,"id":0}` |
//! | GET | `/api/bans` | List banned IPs | — | `["10.0.0.99"]` |
//! | POST | `/api/bans` | Ban an IP | `{"ip":"10.0.0.99"}` | `{"ok":true}` |
//! | DELETE | `/api/bans/<ip>` | Unban an IP | — | `{"ok":true}` |
//! | GET | `/api/stats` | Server statistics | — | `{"users":3,"messages":42,"banned":1}` |
//! | POST | `/api/clear` | Clear all messages (any user) | — | `{"ok":true}` |
//!
//! ## Request/Response examples
//!
//! ### Register a username
//! ```json
//! // Request
//! POST /api/users/register
//! Content-Type: application/json
//!
//! { "username": "alice" }
//!
//! // Response 200
//! { "ok": true, "username": "alice" }
//! ```
//!
//! ### Send a message
//! ```json
//! // Request
//! POST /api/messages
//! Content-Type: application/json
//!
//! { "text": "hello everyone!" }
//!
//! // Response 200
//! { "ok": true, "id": 7 }
//! ```
//!
//! ### Poll for new messages
//! ```text
//! GET /api/messages?after=7
//!
//! // Response 200  (only messages with id > 7)
//! [
//!   {
//!     "id": 8,
//!     "ip": "192.168.1.5",
//!     "username": "alice",
//!     "text": "what's up?",
//!     "time": "2026-07-11T09:20:00.000Z"
//!   }
//! ]
//! ```
//!
//! ### Ban an IP
//! ```json
//! // Request
//! POST /api/bans
//! { "ip": "10.0.0.99" }
//!
//! // Response 200
//! { "ok": true }
//! ```
//!
//! ### Unban an IP
//! ```text
//! DELETE /api/bans/10.0.0.99
//!
//! // Response 200
//! { "ok": true, "removed": "10.0.0.99" }
//! ```

use std::sync::{Arc, Mutex};

use crate::db::Database;
use crate::http::{Request, Response};
use crate::json::Value;

/// Main API dispatcher. Matches the request path/method and calls
/// the appropriate handler.
///
/// The `client_ip` is extracted from the `X-Real-Ip` header (set by
/// the frontend proxy) or falls back to the TCP-level IP.
pub fn handle(
    req: &Request,
    db: &Arc<Mutex<Database>>,
) -> Response {
    // Resolve real client IP (from proxy header or direct connection)
    let real_ip = {
        let forwarded = req.header("x-real-ip");
        if !forwarded.is_empty() {
            forwarded
        } else {
            req.client_ip.clone()
        }
    };

    // Check if user is banned — block ALL API access except /api/whoami
    if req.path != "/api/whoami" {
        let db = db.lock().unwrap();
        if db.is_banned(&real_ip) {
            return Response::forbidden(
                r#"{"error":"you are banned from this server"}"#,
            );
        }
        drop(db);
    }

    // Route
    match (req.method.as_str(), req.path.as_str()) {
        // ── Who am I ───────────────────────────────────────────────
        ("GET", "/api/whoami") => api_whoami(&real_ip, db),

        // ── Users ──────────────────────────────────────────────────
        ("GET", "/api/users") => api_list_users(db),
        ("POST", "/api/users/register") => api_register(&real_ip, req, db),

        // ── Messages ───────────────────────────────────────────────
        ("GET", "/api/messages") => api_get_messages(req, db),
        ("POST", "/api/messages") => api_send_message(&real_ip, req, db),

        // ── Bans ───────────────────────────────────────────────────
        ("GET", "/api/bans") => api_list_bans(db),
        ("POST", "/api/bans") => api_ban(req, db),
        ("DELETE", path) if path.starts_with("/api/bans/") => {
            let ip = path.strip_prefix("/api/bans/").unwrap_or("");
            api_unban(ip, db)
        }

        // ── Stats ──────────────────────────────────────────────────
        ("GET", "/api/stats") => api_stats(db),

        // ── Clear ──────────────────────────────────────────────────
        ("POST", "/api/clear") => api_clear(db),

        _ => Response::not_found(),
    }
}

// ─── Handler implementations ───────────────────────────────────────────

/// `GET /api/whoami`
///
/// Returns the current user's IP, username (if registered), and
/// ban status.
///
/// # Response example
///
/// ```json
/// { "ip": "192.168.1.5", "username": "alice", "banned": false }
/// ```
fn api_whoami(
    ip: &str,
    db: &Arc<Mutex<Database>>,
) -> Response {
    let d = db.lock().unwrap();
    let username = d.get_username(ip).unwrap_or_default();
    let banned = d.is_banned(ip);

    let mut obj = std::collections::BTreeMap::new();
    obj.insert("ip".into(), Value::String(ip.to_string()));
    obj.insert(
        "username".into(),
        Value::String(username),
    );
    obj.insert("banned".into(), Value::Bool(banned));

    Response::json(200, &Value::Object(obj).to_string())
}

/// `GET /api/users`
///
/// # Response example
///
/// ```json
/// { "192.168.1.5": "alice", "10.0.0.2": "bob" }
/// ```
fn api_list_users(db: &Arc<Mutex<Database>>) -> Response {
    let d = db.lock().unwrap();
    Response::json(200, &d.list_users())
}

/// `POST /api/users/register`
///
/// # Request body
///
/// ```json
/// { "username": "alice" }
/// ```
///
/// # Response
///
/// ```json
/// { "ok": true, "username": "alice", "ip": "192.168.1.5" }
/// ```
fn api_register(
    ip: &str,
    req: &Request,
    db: &Arc<Mutex<Database>>,
) -> Response {
    let body = match Value::parse(&req.body) {
        Ok(v) => v,
        Err(e) => {
            return Response::bad_request(&format!(
                r#"{{"error":"invalid json: {}"}}"#,
                e
            ));
        }
    };

    let username = match body.get("username").as_str() {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => {
            return Response::bad_request(
                r#"{"error":"username is required and must be non-empty"}"#,
            );
        }
    };

    // Trim to 32 chars max, strip whitespace
    let username = username.trim().chars().take(32).collect::<String>();
    if username.is_empty() {
        return Response::bad_request(
            r#"{"error":"username cannot be only whitespace"}"#,
        );
    }

    let mut d = db.lock().unwrap();
    d.set_username(ip, &username);

    let mut obj = std::collections::BTreeMap::new();
    obj.insert("ok".into(), Value::Bool(true));
    obj.insert("username".into(), Value::String(username));
    obj.insert("ip".into(), Value::String(ip.to_string()));

    Response::json(200, &Value::Object(obj).to_string())
}

/// `GET /api/messages` or `GET /api/messages?after=N`
///
/// # Query parameter
///
/// * `after` (optional): only return messages with `id > after`
///
/// # Response example
///
/// ```json
/// [
///   {
///     "id": 0,
///     "ip": "192.168.1.5",
///     "username": "alice",
///     "text": "hello!",
///     "time": "2026-07-11T09:15:00.000Z"
///   }
/// ]
/// ```
fn api_get_messages(
    req: &Request,
    db: &Arc<Mutex<Database>>,
) -> Response {
    let d = db.lock().unwrap();
    let body = if let Some(after_str) =
        req.query.split('&').find_map(|p| {
            p.strip_prefix("after=")
        })
    {
        match after_str.parse::<usize>() {
            Ok(n) => d.get_messages_after(n),
            Err(_) => d.get_messages(),
        }
    } else {
        d.get_messages()
    };
    Response::json(200, &body)
}

/// `POST /api/messages`
///
/// # Request body
///
/// ```json
/// { "text": "hello everyone!" }
/// ```
///
/// # Response
///
/// ```json
/// { "ok": true, "id": 7 }
/// ```
fn api_send_message(
    ip: &str,
    req: &Request,
    db: &Arc<Mutex<Database>>,
) -> Response {
    let body = match Value::parse(&req.body) {
        Ok(v) => v,
        Err(e) => {
            return Response::bad_request(&format!(
                r#"{{"error":"invalid json: {}"}}"#,
                e
            ));
        }
    };

    let text = match body.get("text").as_str() {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => {
            return Response::bad_request(
                r#"{"error":"text is required and must be non-empty"}"#,
            );
        }
    };

    // Limit message length to 4096 chars
    let text: String = text.chars().take(4096).collect();

    let mut d = db.lock().unwrap();

    // Ensure user is registered; auto-register with IP as name if not
    let username = d.get_username(ip).unwrap_or_else(|| {
        let auto_name = format!("user_{}", ip.replace('.', "_"));
        d.set_username(ip, &auto_name);
        auto_name
    });

    let id = d.message_count();
    d.add_message(ip, &username, &text);

    let mut obj = std::collections::BTreeMap::new();
    obj.insert("ok".into(), Value::Bool(true));
    obj.insert("id".into(), Value::Number(id as f64));

    Response::json(200, &Value::Object(obj).to_string())
}

/// `GET /api/bans`
///
/// # Response example
///
/// ```json
/// ["10.0.0.99", "192.168.1.200"]
/// ```
fn api_list_bans(db: &Arc<Mutex<Database>>) -> Response {
    let d = db.lock().unwrap();
    Response::json(200, &d.list_bans())
}

/// `POST /api/bans`
///
/// # Request body
///
/// ```json
/// { "ip": "10.0.0.99" }
/// ```
///
/// # Response
///
/// ```json
/// { "ok": true, "banned": "10.0.0.99" }
/// ```
fn api_ban(
    req: &Request,
    db: &Arc<Mutex<Database>>,
) -> Response {
    let body = match Value::parse(&req.body) {
        Ok(v) => v,
        Err(e) => {
            return Response::bad_request(&format!(
                r#"{{"error":"invalid json: {}"}}"#,
                e
            ));
        }
    };

    let ip = match body.get("ip").as_str() {
        Some(ip) if !ip.is_empty() => ip.to_string(),
        _ => {
            return Response::bad_request(
                r#"{"error":"ip is required"}"#,
            );
        }
    };

    let mut d = db.lock().unwrap();
    d.ban_ip(&ip);

    let mut obj = std::collections::BTreeMap::new();
    obj.insert("ok".into(), Value::Bool(true));
    obj.insert("banned".into(), Value::String(ip));

    Response::json(200, &Value::Object(obj).to_string())
}

/// `DELETE /api/bans/<ip>`
///
/// # Response
///
/// ```json
/// { "ok": true, "removed": "10.0.0.99" }
/// ```
fn api_unban(
    ip: &str,
    db: &Arc<Mutex<Database>>,
) -> Response {
    if ip.is_empty() {
        return Response::bad_request(r#"{"error":"ip is required in path"}"#);
    }

    let mut d = db.lock().unwrap();
    let removed = d.unban_ip(ip);

    let mut obj = std::collections::BTreeMap::new();
    obj.insert("ok".into(), Value::Bool(removed));
    if removed {
        obj.insert("removed".into(), Value::String(ip.to_string()));
    } else {
        obj.insert(
            "error".into(),
            Value::String(format!("{} was not banned", ip)),
        );
    }

    Response::json(200, &Value::Object(obj).to_string())
}

/// `GET /api/stats`
///
/// Returns basic server statistics.
///
/// # Response example
///
/// ```json
/// { "users": 3, "messages": 42, "banned": 1 }
/// ```
fn api_stats(db: &Arc<Mutex<Database>>) -> Response {
    let d = db.lock().unwrap();
    let mut obj = std::collections::BTreeMap::new();
    obj.insert(
        "users".into(),
        Value::Number(d.user_count() as f64),
    );
    obj.insert(
        "messages".into(),
        Value::Number(d.message_count() as f64),
    );
    let ban_count = d.ban_count();
    obj.insert("banned".into(), Value::Number(ban_count as f64));

    Response::json(200, &Value::Object(obj).to_string())
}

/// `POST /api/clear`
///
/// Clears all messages from the database.
///
/// # Response
///
/// ```json
/// { "ok": true, "cleared": true }
/// ```
fn api_clear(db: &Arc<Mutex<Database>>) -> Response {
    let mut d = db.lock().unwrap();
    d.clear_messages();

    let mut obj = std::collections::BTreeMap::new();
    obj.insert("ok".into(), Value::Bool(true));
    obj.insert("cleared".into(), Value::Bool(true));

    Response::json(200, &Value::Object(obj).to_string())
}