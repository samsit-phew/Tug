//! # json — Zero-dependency JSON parser & serializer
//!
//! A hand-rolled recursive-descent JSON parser that covers the full
//! [RFC 8259](https://datatracker.ietf.org/doc/html/rfc8259) spec
//! (strings, numbers, booleans, null, arrays, nested objects).
//!
//! ## Quick start
//!
//! ```ignore
//! use tug::json::Value;
//!
//! let v = Value::parse(r#"{"hello": "world", "n": 42}"#).unwrap();
//! assert_eq!(v["hello"].as_str(), Some("world"));
//! assert_eq!(v["n"].as_f64(), Some(42.0));
//! ```
//!
//! ## Design notes
//!
//! * **Allocation**: every string is an owned `String`, every container an
//!   owned `Vec` / `BTreeMap`.  No lifetimes needed — data outlives the
//!   input buffer.
//! * **Error reporting**: positions are counted in bytes from the start of
//!   the input string so you can point the user at the exact character.
//! * **Pretty-printing**: `Value::to_string_pretty(indent)` for human-
//!   readable output, `Value::to_string()` for compact output.

use std::collections::BTreeMap;

// ─── Value ────────────────────────────────────────────────────────────

/// Represents any JSON value.
///
/// # Examples
///
/// Building values programmatically:
/// ```
/// # use tug::json::Value;
/// let mut obj = Value::Object(BTreeMap::new());
/// obj["name"] = Value::String("tug".into());
/// obj["port"] = Value::Number(8080.0);
/// assert_eq!(obj["name"].as_str(), Some("tug"));
/// ```
#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(BTreeMap<String, Value>),
}

impl Value {
    // ── Convenience accessors ─────────────────────────────────────────

    /// Returns the inner `&str` if this is a `String` variant.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    /// Returns the inner `f64` if this is a `Number` variant.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// Returns the inner `bool` if this is a `Bool` variant.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Returns `true` if this is `Null`.
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// Returns `true` if this is an `Array`.
    pub fn is_array(&self) -> bool {
        matches!(self, Value::Array(_))
    }

    /// Returns `true` if this is an `Object`.
    pub fn is_object(&self) -> bool {
        matches!(self, Value::Object(_))
    }

    /// Mutable reference to the inner array. Panics if not an array.
    pub fn as_array_mut(&mut self) -> &mut Vec<Value> {
        match self {
            Value::Array(a) => a,
            _ => panic!("Value::as_array_mut called on non-array"),
        }
    }

    /// Mutable reference to the inner object. Panics if not an object.
    pub fn as_object_mut(&mut self) -> &mut BTreeMap<String, Value> {
        match self {
            Value::Object(o) => o,
            _ => panic!("Value::as_object_mut called on non-object"),
        }
    }

    /// Reference to the inner object. Returns `None` if not an object.
    pub fn as_object(&self) -> Option<&BTreeMap<String, Value>> {
        match self {
            Value::Object(o) => Some(o),
            _ => None,
        }
    }

    /// Reference to the inner array. Returns `None` if not an array.
    pub fn as_array(&self) -> Option<&Vec<Value>> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }

    // ── Indexing ──────────────────────────────────────────────────────

    /// Immutable index into an `Object` by string key.
    /// Returns `&Value::Null` for missing keys (never panics).
    ///
    /// # Example
    /// ```
    /// # use tug::json::Value;
    /// let v = Value::parse(r#"{"a": 1}"#).unwrap();
    /// assert_eq!(v["a"].as_f64(), Some(1.0));
    /// assert!(v["missing"].is_null());
    /// ```
    pub fn get(&self, key: &str) -> &Value {
        match self {
            Value::Object(map) => map.get(key).unwrap_or(&Value::Null),
            _ => &Value::Null,
        }
    }

    /// Mutable index into an `Object` by string key.
    /// Inserts `Value::Null` if the key doesn't exist.
    pub fn get_mut(&mut self, key: &str) -> &mut Value {
        match self {
            Value::Object(map) => map.entry(key.to_string()).or_insert(Value::Null),
            _ => panic!("cannot index non-object with string key"),
        }
    }

    // ── Parsing ───────────────────────────────────────────────────────

    /// Parse a JSON string into a `Value`.
    ///
    /// # Errors
    /// Returns a human-readable error string with byte offset on failure.
    ///
    /// # Example
    /// ```
    /// # use tug::json::Value;
    /// let v = Value::parse(r#"{"users": {"1.2.3.4": "alice"}}"#).unwrap();
    /// assert_eq!(v["users"]["1.2.3.4"].as_str(), Some("alice"));
    /// ```
    pub fn parse(input: &str) -> Result<Value, String> {
        let mut p = Parser { input, pos: 0 };
        p.skip_ws();
        let val = p.parse_value()?;
        p.skip_ws();
        if p.pos < p.input.len() {
            return Err(format!(
                "trailing characters at byte {}",
                p.pos
            ));
        }
        Ok(val)
    }

    // ── Serialization ─────────────────────────────────────────────────

    /// Compact JSON (no extra whitespace).
    pub fn to_string(&self) -> String {
        let mut s = String::new();
        self.write_to(&mut s, 0, false);
        s
    }

    /// Pretty-printed JSON with the given indent width.
    pub fn to_string_pretty(&self, indent: usize) -> String {
        let mut s = String::new();
        self.write_to(&mut s, indent, true);
        s
    }

    fn write_to(&self, out: &mut String, indent: usize, pretty: bool) {
        match self {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => {
                // Print integers without decimal point when possible
                if *n == n.floor() && n.abs() < 1e15 {
                    out.push_str(&format!("{}", *n as i64));
                } else {
                    out.push_str(&format!("{}", n));
                }
            }
            Value::String(s) => {
                out.push('"');
                for ch in s.chars() {
                    match ch {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c if (c as u32) < 0x20 => {
                            out.push_str(&format!("\\u{:04x}", c as u32));
                        }
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            Value::Array(arr) => {
                out.push('[');
                if pretty && !arr.is_empty() {
                    out.push('\n');
                }
                for (i, v) in arr.iter().enumerate() {
                    if pretty {
                        out.push_str(&" ".repeat(indent + 2));
                    }
                    v.write_to(out, indent + 2, pretty);
                    if i + 1 < arr.len() {
                        out.push(',');
                    }
                    if pretty {
                        out.push('\n');
                    }
                }
                if pretty && !arr.is_empty() {
                    out.push_str(&" ".repeat(indent));
                }
                out.push(']');
            }
            Value::Object(map) => {
                out.push('{');
                if pretty && !map.is_empty() {
                    out.push('\n');
                }
                let entries: Vec<_> = map.iter().collect();
                for (i, (k, v)) in entries.iter().enumerate() {
                    if pretty {
                        out.push_str(&" ".repeat(indent + 2));
                    }
                    // key
                    out.push('"');
                    for ch in k.chars() {
                        match ch {
                            '"' => out.push_str("\\\""),
                            '\\' => out.push_str("\\\\"),
                            '\n' => out.push_str("\\n"),
                            '\r' => out.push_str("\\r"),
                            '\t' => out.push_str("\\t"),
                            c if (c as u32) < 0x20 => {
                                out.push_str(&format!("\\u{:04x}", c as u32));
                            }
                            c => out.push(c),
                        }
                    }
                    out.push('"');
                    out.push(':');
                    if pretty {
                        out.push(' ');
                    }
                    v.write_to(out, indent + 2, pretty);
                    if i + 1 < entries.len() {
                        out.push(',');
                    }
                    if pretty {
                        out.push('\n');
                    }
                }
                if pretty && !map.is_empty() {
                    out.push_str(&" ".repeat(indent));
                }
                out.push('}');
            }
        }
    }
}

/// `[]` syntax for immutable access: `v["key"]` returns `&Value`.
/// Returns `&Value::Null` for missing keys.
///
/// # Example
/// ```
/// # use tug::json::Value;
/// let v = Value::parse(r#"{"a": {"b": 1}}"#).unwrap();
/// assert_eq!(v["a"]["b"].as_f64(), Some(1.0));
/// assert!(v["missing"].is_null());
/// ```
impl std::ops::Index<&str> for Value {
    type Output = Value;
    fn index(&self, key: &str) -> &Self::Output {
        self.get(key)
    }
}

// ─── Parser ───────────────────────────────────────────────────────────

struct Parser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn remaining(&self) -> &str {
        &self.input[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.remaining().chars().next()
    }

    fn advance(&mut self) -> Option<char> {
        let ch = self.peek();
        if let Some(c) = ch {
            self.pos += c.len_utf8();
        }
        ch
    }

    fn expect(&mut self, expected: char) -> Result<(), String> {
        match self.advance() {
            Some(c) if c == expected => Ok(()),
            Some(c) => Err(format!(
                "expected '{}' but got '{}' at byte {}",
                expected, c, self.pos
            )),
            None => Err(format!(
                "expected '{}' but reached end of input at byte {}",
                expected, self.pos
            )),
        }
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\n' | '\r' => {
                    self.advance();
                }
                _ => break,
            }
        }
    }

    fn parse_value(&mut self) -> Result<Value, String> {
        self.skip_ws();
        match self.peek() {
            Some('"') => self.parse_string().map(Value::String),
            Some('{') => self.parse_object(),
            Some('[') => self.parse_array(),
            Some('t') | Some('f') => self.parse_bool(),
            Some('n') => self.parse_null(),
            Some('-') | Some('0'..='9') => self.parse_number(),
            Some(c) => Err(format!(
                "unexpected character '{}' at byte {}",
                c, self.pos
            )),
            None => Err("unexpected end of input".into()),
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect('"')?;
        let mut result = String::new();
        loop {
            match self.advance() {
                Some('"') => return Ok(result),
                Some('\\') => {
                    let escaped = match self.advance() {
                        Some('"') => '"',
                        Some('\\') => '\\',
                        Some('/') => '/',
                        Some('n') => '\n',
                        Some('r') => '\r',
                        Some('t') => '\t',
                        Some('b') => '\x08',
                        Some('f') => '\x0c',
                        Some('u') => {
                            // Parse 4 hex digits
                            let hex: String = self
                                .remaining()
                                .chars()
                                .take(4)
                                .collect();
                            if hex.len() != 4 {
                                return Err(format!(
                                    "invalid unicode escape at byte {}",
                                    self.pos
                                ));
                            }
                            let code_point =
                                u32::from_str_radix(&hex, 16).map_err(|_| {
                                    format!("invalid hex in \\u escape at byte {}", self.pos)
                                })?;
                            // Advance past the 4 hex chars
                            for _ in 0..4 {
                                self.advance();
                            }
                            if let Some(ch) =
                                char::from_u32(code_point)
                            {
                                ch
                            } else {
                                return Err(format!(
                                    "invalid unicode code point U+{:04X} at byte {}",
                                    code_point, self.pos
                                ));
                            }
                        }
                        Some(c) => {
                            return Err(format!(
                                "unknown escape '\\{}' at byte {}",
                                c, self.pos
                            ));
                        }
                        None => {
                            return Err("unexpected end of input in string escape".into());
                        }
                    };
                    result.push(escaped);
                }
                Some(c) => {
                    if (c as u32) < 0x20 {
                        return Err(format!(
                            "unescaped control character U+{:04X} at byte {}",
                            c as u32, self.pos
                        ));
                    }
                    result.push(c);
                }
                None => return Err("unterminated string".into()),
            }
        }
    }

    fn parse_number(&mut self) -> Result<Value, String> {
        let start = self.pos;
        // Optional minus
        if self.peek() == Some('-') {
            self.advance();
        }
        // Integer part
        if self.peek() == Some('0') {
            self.advance();
        } else if let Some('1'..='9') = self.peek() {
            while let Some('0'..='9') = self.peek() {
                self.advance();
            }
        } else {
            return Err(format!("invalid number at byte {}", self.pos));
        }
        // Fractional part
        if self.peek() == Some('.') {
            self.advance();
            if let Some('0'..='9') = self.peek() {
                while let Some('0'..='9') = self.peek() {
                    self.advance();
                }
            } else {
                return Err(format!(
                    "expected digit after '.' at byte {}",
                    self.pos
                ));
            }
        }
        // Exponent
        if self.peek() == Some('e') || self.peek() == Some('E') {
            self.advance();
            if self.peek() == Some('+') || self.peek() == Some('-') {
                self.advance();
            }
            if let Some('0'..='9') = self.peek() {
                while let Some('0'..='9') = self.peek() {
                    self.advance();
                }
            } else {
                return Err(format!(
                    "expected digit in exponent at byte {}",
                    self.pos
                ));
            }
        }
        let num_str = &self.input[start..self.pos];
        let n: f64 = num_str
            .parse()
            .map_err(|_| format!("invalid number '{}' at byte {}", num_str, start))?;
        Ok(Value::Number(n))
    }

    fn parse_bool(&mut self) -> Result<Value, String> {
        let start = self.pos;
        match self.peek() {
            Some('t') => {
                for expected in "true".chars() {
                    if self.advance() != Some(expected) {
                        return Err(format!("invalid literal at byte {}", start));
                    }
                }
                Ok(Value::Bool(true))
            }
            Some('f') => {
                for expected in "false".chars() {
                    if self.advance() != Some(expected) {
                        return Err(format!("invalid literal at byte {}", start));
                    }
                }
                Ok(Value::Bool(false))
            }
            _ => unreachable!(),
        }
    }

    fn parse_null(&mut self) -> Result<Value, String> {
        for expected in "null".chars() {
            if self.advance() != Some(expected) {
                return Err(format!("invalid literal 'null' at byte {}", self.pos));
            }
        }
        Ok(Value::Null)
    }

    fn parse_array(&mut self) -> Result<Value, String> {
        self.expect('[')?;
        let mut arr = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.advance();
            return Ok(Value::Array(arr));
        }
        loop {
            arr.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.advance();
                    self.skip_ws();
                }
                Some(']') => {
                    self.advance();
                    return Ok(Value::Array(arr));
                }
                Some(c) => {
                    return Err(format!(
                        "expected ',' or ']' but got '{}' at byte {}",
                        c, self.pos
                    ));
                }
                None => return Err("unterminated array".into()),
            }
        }
    }

    fn parse_object(&mut self) -> Result<Value, String> {
        self.expect('{')?;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.advance();
            return Ok(Value::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            self.expect(':')?;
            let val = self.parse_value()?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.advance();
                }
                Some('}') => {
                    self.advance();
                    return Ok(Value::Object(map));
                }
                Some(c) => {
                    return Err(format!(
                        "expected ',' or '}}' but got '{}' at byte {}",
                        c, self.pos
                    ));
                }
                None => return Err("unterminated object".into()),
            }
        }
    }
}

// ─── Tests ────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_string() {
        let v = Value::parse(r#""hello world""#).unwrap();
        assert_eq!(v.as_str(), Some("hello world"));
    }

    #[test]
    fn parse_number_int() {
        let v = Value::parse("42").unwrap();
        assert_eq!(v.as_f64(), Some(42.0));
    }

    #[test]
    fn parse_number_float() {
        let v = Value::parse("-3.14e2").unwrap();
        assert!((v.as_f64().unwrap() - -314.0).abs() < 1e-10);
    }

    #[test]
    fn parse_nested_object() {
        let v = Value::parse(r#"{"a": {"b": [1, 2, 3]}}"#).unwrap();
        assert_eq!(v["a"]["b"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn roundtrip() {
        // BTreeMap sorts keys alphabetically, so compare parsed values
        let input = r#"{"users": {}, "messages": [], "bans": []}"#;
        let v = Value::parse(input).unwrap();
        let output = v.to_string();
        let v2 = Value::parse(&output).unwrap();
        // Re-parse and compare the canonical form
        assert_eq!(v2.to_string(), v.to_string());
    }

    #[test]
    fn parse_escaped_string() {
        let v = Value::parse(r#""line1\nline2\ttab""#).unwrap();
        assert_eq!(v.as_str(), Some("line1\nline2\ttab"));
    }

    #[test]
    fn parse_bool_null() {
        assert_eq!(Value::parse("true").unwrap().as_bool(), Some(true));
        assert_eq!(Value::parse("false").unwrap().as_bool(), Some(false));
        assert!(Value::parse("null").unwrap().is_null());
    }
}