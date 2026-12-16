//! Raw JSON codec preserving ECMAScript UTF-16 string units.
//!
//! `serde_json` strings are Rust `String`s and cannot retain a lone UTF-16
//! surrogate: `\ud800`, `\ud801` and a literal U+FFFD all collapse to U+FFFD.
//! Legacy Node semantics keep the three views separate:
//! - `JSON.stringify` (well-formed) escapes each lone unit as `\udXXX`,
//!   so a sealed subscription distinguishes raw units;
//! - UTF-8 encoding (`Buffer.from(s, "utf8")`, hash input, WHATWG URL byte
//!   conversion) replaces each lone unit with U+FFFD;
//! - JS string length counts UTF-16 units, a surrogate pair counting 2.
//!
//! This module is that codec for the web-push registration slice: parse raw
//! JSON text into unit-preserving strings, stringify a string exactly as
//! `JSON.stringify` does, and convert lossily only where Node would.
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::fmt;

fn invalid() -> BusinessError {
    BusinessError::invalid("INVALID_RAW_JSON", "Provide a valid JSON value.")
}

/// One ECMAScript string: raw UTF-16 code units, lone surrogates included.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct JsString(Vec<u16>);

impl JsString {
    pub fn from_text(value: &str) -> Self {
        Self(value.encode_utf16().collect())
    }
    pub fn from_units(units: Vec<u16>) -> Self {
        Self(units)
    }
    pub fn units(&self) -> &[u16] {
        &self.0
    }
    /// JS `string.length`: UTF-16 unit count.
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Node UTF-8 view: each lone unit becomes U+FFFD, a valid pair becomes
    /// its scalar. This is the URL-parse and endpoint-hash input.
    pub fn lossy(&self) -> String {
        String::from_utf16_lossy(&self.0)
    }
    pub fn eq_str(&self, value: &str) -> bool {
        self.0.iter().copied().eq(value.encode_utf16())
    }
    /// ASCII view when every unit is ASCII (validated key strings).
    pub fn ascii(&self) -> Option<String> {
        if self.0.iter().all(|u| *u < 128) {
            Some(self.0.iter().map(|u| *u as u8 as char).collect())
        } else {
            None
        }
    }
}

impl fmt::Display for JsString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.lossy())
    }
}

/// JSON value with unit-preserving strings. Objects keep source order and
/// duplicate keys; lookup returns the last value, as JS property access.
#[derive(Clone, Debug, PartialEq)]
pub enum RawJson {
    Null,
    Bool(bool),
    Num(f64),
    Str(JsString),
    Arr(Vec<RawJson>),
    Obj(Vec<(JsString, RawJson)>),
}

impl RawJson {
    pub fn parse(bytes: &[u8]) -> Result<Self, BusinessError> {
        let mut parser = Parser { b: bytes, i: 0 };
        let value = parser.value(0)?;
        parser.ws();
        if parser.i != bytes.len() {
            return Err(invalid());
        }
        Ok(value)
    }

    pub fn parse_str(text: &str) -> Result<Self, BusinessError> {
        Self::parse(text.as_bytes())
    }

    pub fn from_value(value: &Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Bool(b) => Self::Bool(*b),
            Value::Number(n) => Self::Num(n.as_f64().unwrap_or(0.0)),
            Value::String(s) => Self::Str(JsString::from_text(s)),
            Value::Array(items) => Self::Arr(items.iter().map(Self::from_value).collect()),
            Value::Object(map) => Self::Obj(
                map.iter()
                    .map(|(k, v)| (JsString::from_text(k), Self::from_value(v)))
                    .collect(),
            ),
        }
    }

    /// Lossy `serde_json` view for consumers that only read scalars
    /// (preferences): strings take the Node UTF-8 replacement view and a
    /// non-finite number (JS `1e400` -> Infinity) becomes `-1`, which fails
    /// every preference type/range check exactly as Zod rejects Infinity.
    pub fn to_value_lossy(&self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Bool(b) => Value::Bool(*b),
            Self::Num(n) => serde_json::Number::from_f64(*n)
                .map(Value::Number)
                .unwrap_or_else(|| Value::Number(serde_json::Number::from(-1))),
            Self::Str(s) => Value::String(s.lossy()),
            Self::Arr(items) => Value::Array(items.iter().map(Self::to_value_lossy).collect()),
            Self::Obj(pairs) => {
                let mut map = serde_json::Map::new();
                for (k, v) in pairs {
                    map.insert(k.lossy(), v.to_value_lossy());
                }
                Value::Object(map)
            }
        }
    }

    /// Last value for `key`, as JS property access on a parsed object.
    pub fn get(&self, key: &str) -> Option<&Self> {
        match self {
            Self::Obj(pairs) => pairs
                .iter()
                .rev()
                .find(|(k, _)| k.eq_str(key))
                .map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_obj(&self) -> Option<&[(JsString, Self)]> {
        match self {
            Self::Obj(pairs) => Some(pairs),
            _ => None,
        }
    }

    pub fn as_js_str(&self) -> Option<&JsString> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn str_lossy(&self) -> Option<String> {
        self.as_js_str().map(JsString::lossy)
    }

    /// Zod received-type word for this value.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "boolean",
            Self::Num(_) => "number",
            Self::Str(_) => "string",
            Self::Arr(_) => "array",
            Self::Obj(_) => "object",
        }
    }
}

/// ECMAScript well-formed `JSON.stringify` for one string: quotes, short
/// escapes for `"` `\` and controls, `\u00xx` for other C0 controls, raw
/// scalar text otherwise, and `\udXXX` (lowercase) per lone surrogate unit.
pub fn stringify_js_string(units: &[u16]) -> String {
    let mut out = String::with_capacity(units.len() + 2);
    out.push('"');
    for unit in char::decode_utf16(units.iter().copied()) {
        match unit {
            Ok(c) => match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if c < '\u{20}' => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            },
            Err(e) => out.push_str(&format!("\\u{:04x}", e.unpaired_surrogate())),
        }
    }
    out.push('"');
    out
}

const MAX_DEPTH: usize = 128;

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn ws(&mut self) {
        while self
            .peek()
            .is_some_and(|x| matches!(x, b' ' | b'\t' | b'\n' | b'\r'))
        {
            self.i += 1;
        }
    }

    /// One raw UTF-8 scalar at the cursor. Invalid, overlong and CESU-8
    /// (encoded surrogate) sequences are parse errors, as in `serde_json`.
    fn utf8_char(&mut self) -> Result<char, BusinessError> {
        let b0 = self.peek().ok_or_else(invalid)?;
        let (len, min, mut cp): (usize, u32, u32) = match b0 {
            0xC2..=0xDF => (2, 0x80, u32::from(b0 & 0x1F)),
            0xE0..=0xEF => (3, 0x800, u32::from(b0 & 0x0F)),
            0xF0..=0xF4 => (4, 0x10000, u32::from(b0 & 0x07)),
            _ => return Err(invalid()),
        };
        if self.i + len > self.b.len() {
            return Err(invalid());
        }
        for slot in self.b[self.i + 1..self.i + len].iter() {
            if !(0x80..=0xBF).contains(slot) {
                return Err(invalid());
            }
            cp = (cp << 6) | u32::from(slot & 0x3F);
        }
        if cp < min || (0xD800..=0xDFFF).contains(&cp) || cp > 0x10FFFF {
            return Err(invalid());
        }
        self.i += len;
        char::from_u32(cp).ok_or_else(invalid)
    }

    fn string(&mut self) -> Result<JsString, BusinessError> {
        if self.peek() != Some(b'"') {
            return Err(invalid());
        }
        self.i += 1;
        let mut out: Vec<u16> = Vec::new();
        loop {
            match self.peek().ok_or_else(invalid)? {
                b'"' => {
                    self.i += 1;
                    return Ok(JsString(out));
                }
                b'\\' => {
                    self.i += 1;
                    let c = self.peek().ok_or_else(invalid)?;
                    self.i += 1;
                    match c {
                        b'"' | b'\\' | b'/' => out.push(u16::from(c)),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(10),
                        b'r' => out.push(13),
                        b't' => out.push(9),
                        b'u' => {
                            let end = self.i.checked_add(4).ok_or_else(invalid)?;
                            let hex = self.b.get(self.i..end).ok_or_else(invalid)?;
                            if !hex.iter().all(|x| x.is_ascii_hexdigit()) {
                                return Err(invalid());
                            }
                            let text = std::str::from_utf8(hex).map_err(|_| invalid())?;
                            out.push(u16::from_str_radix(text, 16).map_err(|_| invalid())?);
                            self.i = end;
                        }
                        _ => return Err(invalid()),
                    }
                }
                0..=31 => return Err(invalid()),
                x if x < 128 => {
                    out.push(u16::from(x));
                    self.i += 1;
                }
                _ => {
                    let c = self.utf8_char()?;
                    let mut pair = [0u16; 2];
                    out.extend_from_slice(c.encode_utf16(&mut pair));
                }
            }
        }
    }

    fn number(&mut self) -> Result<RawJson, BusinessError> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek() {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                self.i += 1;
                while self.peek().is_some_and(|x| x.is_ascii_digit()) {
                    self.i += 1;
                }
            }
            _ => return Err(invalid()),
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if !self.peek().is_some_and(|x| x.is_ascii_digit()) {
                return Err(invalid());
            }
            while self.peek().is_some_and(|x| x.is_ascii_digit()) {
                self.i += 1;
            }
        }
        if self.peek().is_some_and(|x| matches!(x, b'e' | b'E')) {
            self.i += 1;
            if self.peek().is_some_and(|x| matches!(x, b'+' | b'-')) {
                self.i += 1;
            }
            if !self.peek().is_some_and(|x| x.is_ascii_digit()) {
                return Err(invalid());
            }
            while self.peek().is_some_and(|x| x.is_ascii_digit()) {
                self.i += 1;
            }
        }
        let text = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| invalid())?;
        // Overflow to Infinity matches JS `JSON.parse` (`1e400`).
        text.parse::<f64>().map(RawJson::Num).map_err(|_| invalid())
    }

    fn value(&mut self, depth: usize) -> Result<RawJson, BusinessError> {
        if depth > MAX_DEPTH {
            return Err(invalid());
        }
        self.ws();
        match self.peek().ok_or_else(invalid)? {
            b'n' if self.b[self.i..].starts_with(b"null") => {
                self.i += 4;
                Ok(RawJson::Null)
            }
            b't' if self.b[self.i..].starts_with(b"true") => {
                self.i += 4;
                Ok(RawJson::Bool(true))
            }
            b'f' if self.b[self.i..].starts_with(b"false") => {
                self.i += 5;
                Ok(RawJson::Bool(false))
            }
            b'"' => Ok(RawJson::Str(self.string()?)),
            b'-' | b'0'..=b'9' => self.number(),
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(RawJson::Arr(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(RawJson::Arr(items));
                        }
                        _ => return Err(invalid()),
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut pairs = Vec::new();
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(RawJson::Obj(pairs));
                }
                loop {
                    self.ws();
                    let key = self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(invalid());
                    }
                    self.i += 1;
                    let value = self.value(depth + 1)?;
                    pairs.push((key, value));
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(RawJson::Obj(pairs));
                        }
                        _ => return Err(invalid()),
                    }
                }
            }
            _ => Err(invalid()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units_of(json: &str) -> Vec<u16> {
        RawJson::parse_str(json)
            .unwrap()
            .as_js_str()
            .unwrap()
            .units()
            .to_vec()
    }

    #[test]
    fn parse_preserves_lone_and_paired_surrogate_units() {
        // `JSON.parse` keeps raw units; `serde_json` would collapse these.
        assert_eq!(units_of(r#""\ud800""#), [0xD800]);
        assert_eq!(units_of(r#""\ud801x""#), [0xD801, u16::from(b'x')]);
        assert_eq!(units_of(r#""\udc00""#), [0xDC00]);
        // Reversed pair: two lone units, never combined.
        assert_eq!(units_of(r#""\udc00\ud800""#), [0xDC00, 0xD800]);
        // Valid pair stays two units (the astral scalar U+1F600).
        assert_eq!(units_of(r#""\ud83d\ude00""#), [0xD83D, 0xDE00]);
        assert_eq!(
            units_of("\"\\ud800\\ud83d\\ude00\""),
            [0xD800, 0xD83D, 0xDE00]
        );
        // Escaped pair and raw scalar encode to the same units.
        assert_eq!(units_of("\"\u{1F600}\""), [0xD83D, 0xDE00]);
        assert_eq!(units_of("\"caf\u{e9}\""), units_of(r#""caf\u00e9""#));
    }

    #[test]
    fn parse_decodes_escapes_and_rejects_malformed_text() {
        assert_eq!(
            units_of(r#""a\"b\\c\/\b\f\n\r\t""#),
            [97, 34, 98, 92, 99, 47, 8, 12, 10, 13, 9]
        );
        for bad in [
            "",
            "{} trailing",
            r#""unterminated"#,
            r#""bad \x escape""#,
            r#""bad \u00g0""#,
            r#""bad \u012""#,
            "\"raw\u{1}control\"",
            "01",
            "-",
            "1.",
            "1e",
            "[1,]",
            "{\"a\":1,}",
            "{\"a\" 1}",
            "tru",
        ] {
            assert!(RawJson::parse_str(bad).is_err(), "rejects {bad:?}");
        }
        // CESU-8 encoding of a surrogate and stray invalid bytes are errors.
        assert!(RawJson::parse(b"\"\xED\xA0\x80\"").is_err());
        assert!(RawJson::parse(b"\"\xFF\"").is_err());
        assert!(RawJson::parse(b"\"\xC0\x80\"").is_err());
    }

    #[test]
    fn stringify_matches_well_formed_node_for_lone_surrogates() {
        // Pinned against Node: JSON.stringify("\ud800") === "\"\\ud800\"".
        let cases: &[(Vec<u16>, &str)] = &[
            (vec![0xD800], "\"\\ud800\""),
            (vec![0xDC00], "\"\\udc00\""),
            (vec![0xDC00, 0xD800], "\"\\udc00\\ud800\""),
            (vec![0xD800, 0x61], "\"\\ud800a\""),
            (vec![0xD83D, 0xDE00], "\"\u{1F600}\""),
            (vec![0xFFFD], "\"\u{FFFD}\""),
            (vec![1], "\"\\u0001\""),
            (vec![8, 9, 10, 12, 13], "\"\\b\\t\\n\\f\\r\""),
            (vec![34, 92, 47], "\"\\\"\\\\/\""),
            (vec![0x7F, 0x2028], "\"\u{7F}\u{2028}\""),
        ];
        for (units, expected) in cases {
            assert_eq!(stringify_js_string(units), *expected, "{units:?}");
        }
        // Parse -> stringify round-trips the sealed plaintext spelling.
        let parsed = units_of(r#""a\ud800b""#);
        assert_eq!(stringify_js_string(&parsed), "\"a\\ud800b\"");
    }

    #[test]
    fn lossy_view_collapses_lone_units_but_units_stay_distinct() {
        let high = JsString::from_units(vec![0xD800]);
        let other = JsString::from_units(vec![0xD801]);
        let literal = JsString::from_text("\u{FFFD}");
        assert_eq!(high.lossy(), "\u{FFFD}");
        assert_eq!(high.lossy(), other.lossy());
        assert_eq!(high.lossy(), literal.lossy());
        assert_ne!(high, other);
        assert_ne!(high, literal);
        assert_eq!(
            JsString::from_units(vec![0xD83D, 0xDE00]).lossy(),
            "\u{1F600}"
        );
        // JS length counts units: pair = 2, lone = 1.
        assert_eq!(JsString::from_units(vec![0xD83D, 0xDE00]).len(), 2);
        assert_eq!(high.len(), 1);
        assert!(!high.eq_str("\u{FFFD}"));
        assert!(JsString::from_text("subscribe").eq_str("subscribe"));
    }

    #[test]
    fn duplicate_keys_last_wins_and_number_overflow_is_infinity() {
        let raw = RawJson::parse_str(r#"{"a":1,"a":2}"#).unwrap();
        assert_eq!(raw.get("a"), Some(&RawJson::Num(2.0)));
        let raw = RawJson::parse_str("1e400").unwrap();
        assert_eq!(raw, RawJson::Num(f64::INFINITY));
        assert_eq!(raw.to_value_lossy(), serde_json::json!(-1));
        assert_eq!(
            RawJson::parse_str("-0.5e2").unwrap().to_value_lossy(),
            serde_json::json!(-50.0)
        );
    }

    #[test]
    fn value_round_trip_covers_scalars() {
        // Numbers are JS f64s here: integer spellings come back as floats.
        let value = serde_json::json!({"s": "text", "n": 3.0, "b": true, "z": null, "a": [1.0]});
        let raw = RawJson::from_value(&value);
        assert_eq!(raw.get("s").and_then(RawJson::str_lossy).unwrap(), "text");
        assert_eq!(raw.to_value_lossy(), value);
        assert_eq!(raw.type_name(), "object");
        assert_eq!(RawJson::Null.type_name(), "null");
    }

    #[test]
    fn depth_cap_rejects_pathological_nesting() {
        let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
        assert!(RawJson::parse_str(&deep).is_err());
        let shallow = format!("{}1{}", "[".repeat(64), "]".repeat(64));
        assert!(RawJson::parse_str(&shallow).is_ok());
    }
}
