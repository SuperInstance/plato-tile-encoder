//! plato-tile-encoder — Tile encoding/decoding
//!
//! Multiple codecs: JSON (hand-rolled), binary (384-byte fixed layout), base64 of
//! the binary record.
//!
//! Encoders refuse what they cannot store; nothing is truncated. The binary record
//! keeps `confidence` and `ghost_score` as `f32`, so they lose precision there.
//!
//! ```rust
//! use plato_tile_encoder::{decode_json, encode_base64, encode_binary, encode_json, EncodedTile};
//!
//! let tile = EncodedTile::new("id", "Q?", "A!", &["math"], "math", 0.9);
//! let json = encode_json(&tile).unwrap();
//! let _back = decode_json(&json).unwrap();
//! let bytes = encode_binary(&tile).unwrap();
//! assert_eq!(bytes.len(), 384);
//! let _b64 = encode_base64(&tile).unwrap();
//! ```
#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

use std::collections::HashMap;

/// A question/answer knowledge tile, the value every codec encodes.
#[derive(Debug, Clone, PartialEq)]
pub struct EncodedTile {
    /// Tile identifier. Binary field: 64 bytes.
    pub id: String,
    /// Question text. Binary field: 128 bytes.
    pub question: String,
    /// Answer text. Binary field: 128 bytes.
    pub answer: String,
    /// Free-form tags. Binary field: 20 bytes total, comma-joined.
    pub tags: Vec<String>,
    /// Domain label. Binary field: 32 bytes. JSON decode default `"general"`.
    pub domain: String,
    /// Confidence; [`EncodedTile::new`] clamps to `[0, 1]`, direct field
    /// writes are not checked. Binary: `f32` little-endian.
    pub confidence: f64,
    /// Auxiliary score, unconstrained. Binary: `f32` little-endian.
    pub ghost_score: f64,
    /// Usage counter. Binary: `u32` little-endian.
    pub use_count: u32,
}

impl EncodedTile {
    /// Build a tile with `ghost_score = 0.0`, `use_count = 0`, and
    /// `confidence = conf.clamp(0.0, 1.0)`. A NaN `conf` stays NaN
    /// (`f64::clamp` propagates NaN). Never panics.
    pub fn new(id: &str, q: &str, a: &str, tags: &[&str], domain: &str, conf: f64) -> Self {
        Self {
            id: id.to_string(),
            question: q.to_string(),
            answer: a.to_string(),
            tags: tags.iter().map(|s| s.to_string()).collect(),
            domain: domain.to_string(),
            confidence: conf.clamp(0.0, 1.0),
            ghost_score: 0.0,
            use_count: 0,
        }
    }
}

/// Why a tile could not be encoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodeError {
    /// `confidence` or `ghost_score` is NaN or infinite (or too large for `f32`).
    NotFinite(&'static str),
    /// The field needs more bytes than the binary record has for it.
    TooLong(&'static str),
    /// The field cannot be stored in the binary record: it contains NUL, or it is
    /// a tag that is empty or contains a comma.
    Unstorable(&'static str),
}

impl std::fmt::Display for EncodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFinite(n) => write!(f, "{n} is not a finite number"),
            Self::TooLong(n) => write!(f, "{n} is too long for the binary record"),
            Self::Unstorable(n) => write!(f, "{n} cannot be stored in the binary record"),
        }
    }
}

impl std::error::Error for EncodeError {}

// ── JSON Codec (hand-rolled, no serde) ─────────────────────────────

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Encode tile to a JSON string.
pub fn encode_json(tile: &EncodedTile) -> Result<String, EncodeError> {
    if !tile.confidence.is_finite() {
        return Err(EncodeError::NotFinite("confidence"));
    }
    if !tile.ghost_score.is_finite() {
        return Err(EncodeError::NotFinite("ghost_score"));
    }
    let tags: Vec<String> = tile
        .tags
        .iter()
        .map(|t| format!("\"{}\"", escape_json(t)))
        .collect();
    Ok(format!(
        r#"{{"id":"{}","question":"{}","answer":"{}","tags":[{}],"domain":"{}","confidence":{:?},"ghost_score":{:?},"use_count":{}}}"#,
        escape_json(&tile.id),
        escape_json(&tile.question),
        escape_json(&tile.answer),
        tags.join(","),
        escape_json(&tile.domain),
        tile.confidence,
        tile.ghost_score,
        tile.use_count
    ))
}

/// Decode a tile from a JSON object. `id`, `question` and `answer` are required.
/// Returns `None` for text that is not valid JSON, a repeated key, or a known
/// field of the wrong type. Unknown fields are ignored.
pub fn decode_json(s: &str) -> Option<EncodedTile> {
    let mut p = Parser { s, at: 0 };
    let Value::Object(mut map) = p.value(0)? else {
        return None;
    };
    p.space();
    if p.at != s.len() {
        return None;
    }
    let mut text = |key: &str, default: Option<&str>| match map.remove(key) {
        Some(Value::Str(v)) => Some(v),
        None => default.map(str::to_string),
        _ => None,
    };
    let id = text("id", None)?;
    let question = text("question", None)?;
    let answer = text("answer", None)?;
    let domain = text("domain", Some("general"))?;
    let mut number = |key: &str, default: f64| match map.remove(key) {
        Some(Value::Num(v)) => Some(v),
        None => Some(default),
        _ => None,
    };
    let confidence = number("confidence", 0.5)?;
    let ghost_score = number("ghost_score", 0.0)?;
    let uses = number("use_count", 0.0)?;
    if uses.fract() != 0.0 || !(0.0..=f64::from(u32::MAX)).contains(&uses) {
        return None;
    }
    let tags = match map.remove("tags") {
        None => Vec::new(),
        Some(Value::Array(items)) => items
            .into_iter()
            .map(|v| match v {
                Value::Str(t) => Some(t),
                _ => None,
            })
            .collect::<Option<_>>()?,
        _ => return None,
    };
    Some(EncodedTile {
        id,
        question,
        answer,
        tags,
        domain,
        confidence,
        ghost_score,
        use_count: uses as u32,
    })
}

enum Value {
    Str(String),
    Num(f64),
    Array(Vec<Value>),
    Object(HashMap<String, Value>),
    Other,
}

/// Nesting allowed in unknown fields.
const MAX_DEPTH: u32 = 32;

struct Parser<'a> {
    s: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn space(&mut self) {
        let rest = &self.s[self.at..];
        self.at += rest.len() - rest.trim_start_matches([' ', '\t', '\n', '\r']).len();
    }

    fn eat(&mut self, token: &str) -> bool {
        self.space();
        let found = self.s[self.at..].starts_with(token);
        if found {
            self.at += token.len();
        }
        found
    }

    fn next_char(&mut self) -> Option<char> {
        let c = self.s[self.at..].chars().next()?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn value(&mut self, depth: u32) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        if self.eat("{") {
            let mut map = HashMap::new();
            if self.eat("}") {
                return Some(Value::Object(map));
            }
            loop {
                if !self.eat("\"") {
                    return None;
                }
                let key = self.string()?;
                if !self.eat(":") {
                    return None;
                }
                if map.insert(key, self.value(depth + 1)?).is_some() {
                    return None;
                }
                if self.eat("}") {
                    return Some(Value::Object(map));
                }
                if !self.eat(",") {
                    return None;
                }
            }
        }
        if self.eat("[") {
            let mut items = Vec::new();
            if self.eat("]") {
                return Some(Value::Array(items));
            }
            loop {
                items.push(self.value(depth + 1)?);
                if self.eat("]") {
                    return Some(Value::Array(items));
                }
                if !self.eat(",") {
                    return None;
                }
            }
        }
        if self.eat("\"") {
            return self.string().map(Value::Str);
        }
        if self.eat("true") || self.eat("false") || self.eat("null") {
            return Some(Value::Other);
        }
        self.number()
    }

    fn number(&mut self) -> Option<Value> {
        let rest = &self.s[self.at..];
        let len = rest
            .find(|c: char| !matches!(c, '0'..='9' | '-' | '+' | '.' | 'e' | 'E'))
            .unwrap_or(rest.len());
        let text = &rest[..len];
        if !text.starts_with(|c: char| c == '-' || c.is_ascii_digit()) {
            return None;
        }
        let n: f64 = text.parse().ok()?;
        self.at += len;
        n.is_finite().then_some(Value::Num(n))
    }

    /// The rest of a string whose opening quote has been read.
    fn string(&mut self) -> Option<String> {
        let mut out = String::new();
        loop {
            match self.next_char()? {
                '"' => return Some(out),
                '\\' => out.push(match self.next_char()? {
                    c @ ('"' | '\\' | '/') => c,
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'u' => self.unicode()?,
                    _ => return None,
                }),
                c if c < ' ' => return None,
                c => out.push(c),
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let digits = self.s.get(self.at..self.at + 4)?;
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.at += 4;
        u32::from_str_radix(digits, 16).ok()
    }

    fn unicode(&mut self) -> Option<char> {
        let first = self.hex4()?;
        if !(0xD800..0xDC00).contains(&first) {
            return char::from_u32(first);
        }
        if !self.s[self.at..].starts_with("\\u") {
            return None;
        }
        self.at += 2;
        let second = self.hex4()?;
        if !(0xDC00..0xE000).contains(&second) {
            return None;
        }
        char::from_u32(0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00))
    }
}

// ── Binary Codec (384-byte compact) ────────────────────────────────

const BINARY_SIZE: usize = 384;

/// Encode a tile into the fixed 384-byte layout:
///
/// | offset | bytes | field |
/// |---|---|---|
/// | 0 | 64 | `id`, UTF-8, NUL-padded |
/// | 64 | 128 | `question` |
/// | 192 | 128 | `answer` |
/// | 320 | 32 | `domain` |
/// | 352 | 20 | `tags.join(",")` |
/// | 372 | 4 | `confidence` as `f32` LE |
/// | 376 | 4 | `ghost_score` as `f32` LE |
/// | 380 | 4 | `use_count` `u32` LE |
///
/// 64 + 128 + 128 + 32 + 20 + 4 + 4 + 4 = 384. Nothing is truncated: a
/// string longer than its field, a field containing NUL, an empty tag or a
/// tag containing `,` is refused with [`EncodeError`], as is a score that
/// is not a finite `f32`.
pub fn encode_binary(tile: &EncodedTile) -> Result<[u8; BINARY_SIZE], EncodeError> {
    if tile.tags.iter().any(|t| t.is_empty() || t.contains(',')) {
        return Err(EncodeError::Unstorable("tags"));
    }
    let tags = tile.tags.join(",");
    let mut buf = [0u8; BINARY_SIZE];
    let mut offset = 0;
    for (name, text, width) in [
        ("id", tile.id.as_str(), 64),
        ("question", &tile.question, 128),
        ("answer", &tile.answer, 128),
        ("domain", &tile.domain, 32),
        ("tags", &tags, 20),
    ] {
        if text.contains('\0') {
            return Err(EncodeError::Unstorable(name));
        }
        if text.len() > width {
            return Err(EncodeError::TooLong(name));
        }
        buf[offset..offset + text.len()].copy_from_slice(text.as_bytes());
        offset += width;
    }
    for (name, value) in [
        ("confidence", tile.confidence),
        ("ghost_score", tile.ghost_score),
    ] {
        let value = value as f32;
        if !value.is_finite() {
            return Err(EncodeError::NotFinite(name));
        }
        buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        offset += 4;
    }
    buf[offset..offset + 4].copy_from_slice(&tile.use_count.to_le_bytes());
    Ok(buf)
}

/// Decode a tile from exactly 384 bytes. Returns `None` for any other length, text
/// that is not UTF-8, bytes after a field's first NUL, or a score that is not finite.
pub fn decode_binary(bytes: &[u8]) -> Option<EncodedTile> {
    if bytes.len() != BINARY_SIZE {
        return None;
    }
    let mut offset = 0;
    let id = read_str(bytes, &mut offset, 64)?;
    let question = read_str(bytes, &mut offset, 128)?;
    let answer = read_str(bytes, &mut offset, 128)?;
    let domain = read_str(bytes, &mut offset, 32)?;
    let tags_str = read_str(bytes, &mut offset, 20)?;
    let tags: Vec<String> = if tags_str.is_empty() {
        Vec::new()
    } else {
        tags_str.split(',').map(|s| s.to_string()).collect()
    };
    let confidence = f32::from_le_bytes(bytes[offset..offset + 4].try_into().ok()?) as f64;
    offset += 4;
    let ghost_score = f32::from_le_bytes(bytes[offset..offset + 4].try_into().ok()?) as f64;
    offset += 4;
    let use_count = u32::from_le_bytes(bytes[offset..offset + 4].try_into().ok()?);
    if !confidence.is_finite() || !ghost_score.is_finite() {
        return None;
    }
    Some(EncodedTile {
        id,
        question,
        answer,
        tags,
        domain,
        confidence,
        ghost_score,
        use_count,
    })
}

fn read_str(bytes: &[u8], offset: &mut usize, width: usize) -> Option<String> {
    let slice = bytes.get(*offset..*offset + width)?;
    let end = slice.iter().position(|&b| b == 0).unwrap_or(width);
    if slice[end..].iter().any(|&b| b != 0) {
        return None;
    }
    *offset += width;
    String::from_utf8(slice[..end].to_vec()).ok()
}

// ── Base64 Codec ───────────────────────────────────────────────────

/// Encode tile to base64 string (binary format, base64 encoded).
pub fn encode_base64(tile: &EncodedTile) -> Result<String, EncodeError> {
    Ok(base64_encode(&encode_binary(tile)?))
}

/// Decode tile from base64 string.
pub fn decode_base64(s: &str) -> Option<EncodedTile> {
    let bytes = base64_decode(s)?;
    decode_binary(&bytes)
}

// Hand-rolled base64 (no deps)
const B64_CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(data: &[u8]) -> String {
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_CHARS[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_CHARS[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_CHARS[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_CHARS[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Accepts standard base64, padded or not; `None` for anything else.
fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let body = s.trim_end_matches('=');
    let padding = s.len() - body.len();
    if body.len() > BINARY_SIZE * 2
        || body.len() % 4 == 1
        || (padding > 0 && (padding > 2 || s.len() % 4 != 0))
    {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    let (mut bits, mut have) = (0u32, 0);
    for c in body.bytes() {
        bits = (bits << 6) | u32::from(char_to_b64(c)?);
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    (bits == 0).then_some(out)
}

fn char_to_b64(c: u8) -> Option<u8> {
    if c.is_ascii_uppercase() {
        Some(c - b'A')
    } else if c.is_ascii_lowercase() {
        Some(c - b'a' + 26)
    } else if c.is_ascii_digit() {
        Some(c - b'0' + 52)
    } else if c == b'+' {
        Some(62)
    } else if c == b'/' {
        Some(63)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tile() -> EncodedTile {
        EncodedTile::new(
            "pyth-t1",
            "What is a²+b²=c²?",
            "Pythagorean theorem",
            &["math", "geometry"],
            "math",
            0.95,
        )
    }

    #[test]
    fn test_json_roundtrip() {
        let tile = sample_tile();
        let json = encode_json(&tile).unwrap();
        let back = decode_json(&json).unwrap();
        assert_eq!(back.id, tile.id);
        assert_eq!(back.question, tile.question);
        assert_eq!(back.answer, tile.answer);
        assert_eq!(back.domain, tile.domain);
        assert_eq!(back.tags, tile.tags);
        assert!((back.confidence - tile.confidence).abs() < 0.001);
    }

    #[test]
    fn test_json_escape() {
        let tile = EncodedTile::new("x", "line1\nline2", "tab\there", &[], "d", 0.5);
        let json = encode_json(&tile).unwrap();
        assert!(json.contains("\\n"));
        assert!(json.contains("\\t"));
        let back = decode_json(&json).unwrap();
        assert_eq!(back.question, "line1\nline2");
        assert_eq!(back.answer, "tab\there");
    }

    #[test]
    fn test_binary_size() {
        let bytes = encode_binary(&sample_tile()).unwrap();
        assert_eq!(bytes.len(), 384);
    }

    #[test]
    fn test_binary_roundtrip() {
        let tile = sample_tile();
        let bytes = encode_binary(&tile).unwrap();
        let back = decode_binary(&bytes).unwrap();
        assert_eq!(back.id, tile.id);
        assert_eq!(back.question, tile.question);
        assert_eq!(back.answer, tile.answer);
        assert_eq!(back.domain, tile.domain);
        assert!((back.confidence - tile.confidence).abs() < 0.001);
    }

    #[test]
    fn test_binary_preserves_tags() {
        let tile = EncodedTile::new("t1", "Q", "A", &["a", "b", "c"], "d", 0.5);
        let back = decode_binary(&encode_binary(&tile).unwrap()).unwrap();
        assert_eq!(back.tags, vec!["a", "b", "c"]);
    }

    #[test]
    fn test_binary_too_short() {
        assert!(decode_binary(&[0u8; 100]).is_none());
    }

    #[test]
    fn test_binary_empty_fields() {
        let tile = EncodedTile::new("", "", "", &[], "", 0.0);
        let back = decode_binary(&encode_binary(&tile).unwrap()).unwrap();
        assert_eq!(back.id, "");
    }

    #[test]
    fn test_base64_roundtrip() {
        let tile = sample_tile();
        let b64 = encode_base64(&tile).unwrap();
        assert!(!b64.is_empty());
        let back = decode_base64(&b64).unwrap();
        assert_eq!(back.id, tile.id);
        assert_eq!(back.question, tile.question);
        assert_eq!(back.answer, tile.answer);
    }

    #[test]
    fn test_base64_invalid() {
        assert!(decode_base64("!!!not base64!!!").is_none());
    }

    #[test]
    fn test_binary_confidence_precision() {
        let tile = EncodedTile::new("t", "Q", "A", &[], "d", 0.123456789);
        let back = decode_binary(&encode_binary(&tile).unwrap()).unwrap();
        // f32 precision ~6 digits
        assert!((back.confidence - 0.123456789).abs() < 0.0001);
    }

    #[test]
    fn test_json_with_quotes() {
        let tile = EncodedTile::new("t", "He said \"hello\"", "Yes", &[], "d", 0.5);
        let json = encode_json(&tile).unwrap();
        let back = decode_json(&json).unwrap();
        assert_eq!(back.question, "He said \"hello\"");
    }

    #[test]
    fn test_binary_use_count() {
        let tile = EncodedTile::new("t", "Q", "A", &[], "d", 0.5);
        let mut t2 = tile.clone();
        t2.use_count = 42;
        let back = decode_binary(&encode_binary(&t2).unwrap()).unwrap();
        assert_eq!(back.use_count, 42);
    }

    #[test]
    fn test_binary_ghost_score() {
        let mut tile = sample_tile();
        tile.ghost_score = 0.75;
        let back = decode_binary(&encode_binary(&tile).unwrap()).unwrap();
        assert!((back.ghost_score - 0.75).abs() < 0.01);
    }

    #[test]
    fn test_json_invalid() {
        assert!(decode_json("not json").is_none());
        assert!(decode_json("{}").is_none()); // missing id
    }

    #[test]
    fn test_new_clamps_confidence() {
        let tile = EncodedTile::new("t", "Q", "A", &[], "d", 5.0);
        assert!(tile.confidence <= 1.0);
    }

    #[test]
    fn test_long_string_is_refused() {
        let long_q = "x".repeat(200);
        let tile = EncodedTile::new("t", &long_q, "A", &[], "d", 0.5);
        assert_eq!(encode_binary(&tile), Err(EncodeError::TooLong("question")));
    }
}
