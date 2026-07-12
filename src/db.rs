//! # db — JSON-file-backed database for tug
//!
//! All state lives in a **single JSON file** (`tug_db.json` by default)
//! with three top-level keys:
//!
//! ```json
//! {
//!   "users":   { "192.168.1.5": "alice", "10.0.0.2": "bob" },
//!   "messages": [
//!     {
//!       "id":       0,
//!       "ip":       "192.168.1.5",
//!       "username": "alice",
//!       "text":     "hello everyone!",
//!       "time":     "2026-07-11T14:30:00+05:45"
//!     }
//!   ],
//!   "bans": ["10.0.0.99", "192.168.1.200"]
//! }
//! ```
//!
//! ## Thread safety
//!
//! The [`Database`] is always wrapped in `Arc<Mutex<Database>>` so
//! concurrent API handlers can safely read/write.  Every mutation
//! call `save()` to persist to disk immediately (write-ahead, single-
//! file, no WAL — good enough for a tiny group chat).
//!
//! ## Usage example
//!
//! ```ignore
//! use std::sync::{Arc, Mutex};
//! use tug::db::Database;
//!
//! let db = Arc::new(Mutex::new(Database::load_or_create("tug_db.json")));
//!
//! // Register a user
//! {
//!     let mut d = db.lock().unwrap();
//!     d.set_username("192.168.1.5", "alice");
//! }
//!
//! // Send a message
//! {
//!     let mut d = db.lock().unwrap();
//!     d.add_message("192.168.1.5", "alice", "hello!");
//! }
//! ```

use crate::json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

// ─── Database struct ───────────────────────────────────────────────────

/// The entire application state, backed by a JSON file.
///
/// # JSON schema
///
/// ```json
/// {
///   "users":    { "<ip>": "<username>", ... },
///   "messages": [ { "id": <u64>, "ip": "<ip>", "username": "<name>",
///                   "text": "<msg>", "time": "<ISO 8601>" }, ... ],
///   "bans":     [ "<ip>", ... ]
/// }
/// ```
#[derive(Debug)]
pub struct Database {
    /// Path to the JSON file on disk.
    path: String,
    /// The root JSON value (always an object).
    root: Value,
}

impl Database {
    /// Load the database from `path`, or create a fresh empty one.
    ///
    /// If the file doesn't exist or contains invalid JSON, a new
    /// database with empty `users`, `messages`, and `bans` is created
    /// and immediately saved.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let db = Database::load_or_create("tug_db.json");
    /// assert_eq!(db.list_users().len(), 0);
    /// ```
    pub fn load_or_create(path: &str) -> Self {
        let root = if let Ok(content) = fs::read_to_string(path) {
            match Value::parse(&content) {
                Ok(v) if v.is_object() => v,
                _ => Self::empty_root(),
            }
        } else {
            Self::empty_root()
        };

        let db = Database {
            path: path.to_string(),
            root,
        };

        // Ensure all three keys exist (handles partial files)
        let mut db = db;
        db.ensure_structure();
        db
    }

    fn empty_root() -> Value {
        let mut map = BTreeMap::new();
        map.insert("users".into(), Value::Object(BTreeMap::new()));
        map.insert("messages".into(), Value::Array(Vec::new()));
        map.insert("bans".into(), Value::Array(Vec::new()));
        Value::Object(map)
    }

    fn ensure_structure(&mut self) {
        if self.root.get("users").is_null() {
            self.root.get_mut("users").clone_from(&Value::Object(BTreeMap::new()));
            *self.root.get_mut("users") = Value::Object(BTreeMap::new());
        }
        if self.root.get("messages").is_null() {
            *self.root.get_mut("messages") = Value::Array(Vec::new());
        }
        if self.root.get("bans").is_null() {
            *self.root.get_mut("bans") = Value::Array(Vec::new());
        }
        self.save();
    }

    /// Persist the current state to disk.
    ///
    /// Uses atomic-ish write: writes to a `.tmp` file first, then
    /// renames.  Not truly atomic on all filesystems but avoids
    /// corrupt half-writes in most cases.
    fn save(&self) {
        let json = self.root.to_string_pretty(2);
        let tmp_path = format!("{}.tmp", self.path);
        if fs::write(&tmp_path, &json).is_err() {
            eprintln!("[tug::db] WARNING: failed to write {}", tmp_path);
            return;
        }
        if fs::rename(&tmp_path, &self.path).is_err() {
            eprintln!(
                "[tug::db] WARNING: failed to rename {} → {}",
                tmp_path, self.path
            );
        }
    }

    // ── User operations ───────────────────────────────────────────────

    /// Set (or update) a username for the given IP.
    ///
    /// If the IP already has a username, it gets overwritten.
    /// The change is saved to disk immediately.
    ///
    /// # Request example
    ///
    /// ```json
    /// POST /api/users/register
    /// { "username": "alice" }
    /// ```
    pub fn set_username(&mut self, ip: &str, username: &str) {
        *self.root.get_mut("users").get_mut(ip) =
            Value::String(username.to_string());
        self.save();
    }

    /// Look up a username by IP. Returns `None` if the IP is not
    /// registered.
    pub fn get_username(&self, ip: &str) -> Option<String> {
        let u = self.root.get("users").get(ip);
        u.as_str().map(|s| s.to_string())
    }

    /// Return all registered users as a JSON object string.
    ///
    /// # Response example
    ///
    /// ```json
    /// {
    ///   "192.168.1.5": "alice",
    ///   "10.0.0.2": "bob"
    /// }
    /// ```
    pub fn list_users(&self) -> String {
        self.root.get("users").to_string_pretty(2)
    }

    /// Return the number of registered users.
    pub fn user_count(&self) -> usize {
        self.root
            .get("users")
            .as_object()
            .map(|m| m.len())
            .unwrap_or(0)
    }

    // ── Message operations ────────────────────────────────────────────

    /// Append a new message to the database.
    ///
    /// The `id` is auto-incremented (current array length).
    /// The `time` is set to the current UTC time in ISO 8601.
    ///
    /// # Stored message format
    ///
    /// ```json
    /// {
    ///   "id":       0,
    ///   "ip":       "192.168.1.5",
    ///   "username": "alice",
    ///   "text":     "hello!",
    ///   "time":     "2026-07-11T09:15:00Z"
    /// }
    /// ```
    ///
    /// # Request example
    ///
    /// ```json
    /// POST /api/messages
    /// { "text": "hello!" }
    /// ```
    pub fn add_message(
        &mut self,
        ip: &str,
        username: &str,
        text: &str,
    ) {
        let msgs = self
            .root
            .get_mut("messages")
            .as_array_mut();
        let id = msgs.len() as f64;
        let time = Self::now_iso8601();

        let mut msg = BTreeMap::new();
        msg.insert("id".into(), Value::Number(id));
        msg.insert("ip".into(), Value::String(ip.to_string()));
        msg.insert("username".into(), Value::String(username.to_string()));
        msg.insert("text".into(), Value::String(text.to_string()));
        msg.insert("time".into(), Value::String(time));

        msgs.push(Value::Object(msg));
        self.save();
    }

    /// Get all messages as a JSON array string.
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
    ///     "time": "2026-07-11T09:15:00Z"
    ///   }
    /// ]
    /// ```
    pub fn get_messages(&self) -> String {
        self.root.get("messages").to_string_pretty(2)
    }

    /// Get messages with id > `after` (for polling new messages).
    ///
    /// # Example request
    ///
    /// ```text
    /// GET /api/messages?after=5
    /// ```
    ///
    /// Returns only messages whose `id` is strictly greater than 5.
    pub fn get_messages_after(&self, after: usize) -> String {
        if let Some(arr) = self.root.get("messages").as_array() {
            let filtered: Vec<Value> = arr
                .iter()
                .filter(|m| {
                    m.get("id")
                        .as_f64()
                        .map(|id| id as usize > after)
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            Value::Array(filtered).to_string_pretty(2)
        } else {
            "[]".to_string()
        }
    }

    /// Return the total number of messages.
    pub fn message_count(&self) -> usize {
        self.root
            .get("messages")
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0)
    }

    // ── Ban operations ────────────────────────────────────────────────

    /// Add an IP to the ban list.
    ///
    /// If the IP is already banned, this is a no-op.
    ///
    /// # Request example
    ///
    /// ```json
    /// POST /api/bans
    /// { "ip": "10.0.0.99" }
    /// ```
    pub fn ban_ip(&mut self, ip: &str) {
        let bans = self.root.get_mut("bans").as_array_mut();
        let already = bans.iter().any(|v| v.as_str() == Some(ip));
        if !already {
            bans.push(Value::String(ip.to_string()));
            self.save();
        }
    }

    /// Remove an IP from the ban list.
    ///
    /// # Request example
    ///
    /// ```text
    /// DELETE /api/bans/10.0.0.99
    /// ```
    pub fn unban_ip(&mut self, ip: &str) -> bool {
        let bans = self.root.get_mut("bans").as_array_mut();
        let before = bans.len();
        bans.retain(|v| v.as_str() != Some(ip));
        if bans.len() != before {
            self.save();
            true
        } else {
            false
        }
    }

    /// Check if an IP is banned.
    pub fn is_banned(&self, ip: &str) -> bool {
        self.root
            .get("bans")
            .as_array()
            .map(|a| a.iter().any(|v| v.as_str() == Some(ip)))
            .unwrap_or(false)
    }

    /// Return the ban list as a JSON array string.
    ///
    /// # Response example
    ///
    /// ```json
    /// ["10.0.0.99", "192.168.1.200"]
    /// ```
    pub fn list_bans(&self) -> String {
        self.root.get("bans").to_string_pretty(2)
    }

    /// Return the number of banned IPs.
    pub fn ban_count(&self) -> usize {
        self.root
            .get("bans")
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0)
    }

    /// Clear all messages from the database.
    pub fn clear_messages(&mut self) {
        *self.root.get_mut("messages") = Value::Array(Vec::new());
        self.save();
    }

    // ── Helpers ───────────────────────────────────────────────────────

    /// Current time in ISO 8601 format (UTC).
    ///
    /// Example: `"2026-07-11T09:15:00Z"`
    fn now_iso8601() -> String {
        let duration = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let secs = duration.as_secs();
        let nanos = duration.subsec_nanos();

        // Calculate date/time from seconds since epoch
        let (year, month, day, hour, min, sec) =
            Self::secs_to_date(secs);

        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            year, month, day, hour, min, sec, nanos / 1_000_000
        )
    }

    /// Convert seconds since Unix epoch to (year, month, day, hour, min, sec).
    /// Simplified algorithm — doesn't handle leap seconds.
    fn secs_to_date(total_secs: u64) -> (u64, u64, u64, u64, u64, u64) {
        let days = total_secs / 86400;
        let time_of_day = total_secs % 86400;
        let hour = time_of_day / 3600;
        let min = (time_of_day % 3600) / 60;
        let sec = time_of_day % 60;

        // Days from year 1970
        let mut year = 1970u64;
        let mut remaining_days = days;

        loop {
            let days_in_year = if Self::is_leap(year) {
                366
            } else {
                365
            };
            if remaining_days < days_in_year {
                break;
            }
            remaining_days -= days_in_year;
            year += 1;
        }

        let leap = Self::is_leap(year);
        let month_days: [u64; 12] = if leap {
            [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
        } else {
            [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
        };

        let mut month = 1u64;
        for &md in &month_days {
            if remaining_days < md {
                break;
            }
            remaining_days -= md;
            month += 1;
        }

        let day = remaining_days + 1;
        (year, month, day, hour, min, sec)
    }

    fn is_leap(year: u64) -> bool {
        (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
    }
}