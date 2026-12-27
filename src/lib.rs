#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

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

/// Encode a tile as one line of compact JSON (no whitespace), keys in
/// the fixed order `id, question, answer, tags, domain, confidence,
/// ghost_score, use_count`. Floats are printed with `{:.6}` (six decimal
/// places), so `confidence` round-trips to within 5e-7. Control
/// characters below U+0020 are escaped. Never panics.
pub fn encode_json(tile: &EncodedTile) -> String {
    let tags: Vec<String> = tile
        .tags
        .iter()
        .map(|t| format!("\"{}\"", escape_json(t)))
        .collect();
    format!(
        r#"{{"id":"{}","question":"{}","answer":"{}","tags":[{}],"domain":"{}","confidence":{:.6},"ghost_score":{:.6},"use_count":{}}}"#,
        escape_json(&tile.id),
        escape_json(&tile.question),
        escape_json(&tile.answer),
        tags.join(","),
        escape_json(&tile.domain),
        tile.confidence,
        tile.ghost_score,
        tile.use_count
    )
}

/// Decode the compact JSON written by [`encode_json`].
///
/// This is a key-search decoder, not a general JSON parser: it finds the
/// first occurrence of `"key":` with **no whitespace around the colon**.
/// Returns `None` if `id`, `question` or `answer` is missing or is an
/// unterminated / badly escaped string. Missing optional keys default to
/// `domain = "general"`, `confidence = 0.5`, `ghost_score = 0.0`,
/// `use_count = 0`, `tags = []`; a malformed tags array decodes as `[]`.
/// `use_count` is read as `f64` and cast with `as u32` (saturating,
/// negatives become 0).
pub fn decode_json(s: &str) -> Option<EncodedTile> {
    let id = extract_str(s, "\"id\"")?;
    let question = extract_str(s, "\"question\"")?;
    let answer = extract_str(s, "\"answer\"")?;
    let domain = extract_str(s, "\"domain\"").unwrap_or_else(|| "general".to_string());
    let confidence = extract_f64(s, "\"confidence\"").unwrap_or(0.5);
    let ghost_score = extract_f64(s, "\"ghost_score\"").unwrap_or(0.0);
    let use_count = extract_f64(s, "\"use_count\"").unwrap_or(0.0) as u32;
    let tags = extract_str_array(s, "\"tags\"");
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

/// Read a JSON string body from `chars`, which must be positioned just
/// after the opening quote. Consumes through the closing quote. Decodes
/// `\" \\ \/ \n \r \t \b \f \uXXXX`; a `\u` escape that is not a
/// Unicode scalar value (e.g. a lone surrogate) becomes U+FFFD. Returns
/// `None` on an unterminated string or a malformed escape.
fn read_json_string(chars: &mut std::str::Chars<'_>) -> Option<String> {
    let mut out = String::new();
    loop {
        let c = chars.next()?;
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' => out.push('\u{0008}'),
                'f' => out.push('\u{000c}'),
                'u' => {
                    let mut code = 0u32;
                    for _ in 0..4 {
                        code = code * 16 + chars.next()?.to_digit(16)?;
                    }
                    out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
}

fn extract_str(s: &str, key: &str) -> Option<String> {
    let pat = format!("{}:\"", key);
    let start = s.find(&pat)?;
    let mut chars = s[start + pat.len()..].chars();
    read_json_string(&mut chars)
}

fn extract_f64(s: &str, key: &str) -> Option<f64> {
    let pat = format!("{}:", key);
    let start = s.find(&pat)?;
    let rest = &s[start + pat.len()..];
    let end = rest.find([',', '}'])?;
    rest[..end].trim().parse().ok()
}

/// Parse `"key":[ "a", "b" ]`. Missing key or malformed array → empty vec.
fn extract_str_array(s: &str, key: &str) -> Vec<String> {
    let pat = format!("{}:[", key);
    let start = match s.find(&pat) {
        Some(i) => i + pat.len(),
        None => return Vec::new(),
    };
    let mut chars = s[start..].chars();
    let mut results = Vec::new();
    loop {
        match chars.next() {
            Some(']') | None => return results,
            Some('"') => match read_json_string(&mut chars) {
                Some(t) => results.push(t),
                None => return Vec::new(),
            },
            Some(',') => {}
            Some(c) if c.is_whitespace() => {}
            Some(_) => return Vec::new(),
        }
    }
}

// ── Binary Codec (384-byte compact) ────────────────────────────────

const BINARY_SIZE: usize = 384;

/// Encode a tile into the fixed 384-byte layout:
///
/// | offset | bytes | field |
/// |---|---|---|
/// | 0 | 64 | `id` (UTF-8, NUL-padded) |
/// | 64 | 128 | `question` |
/// | 192 | 128 | `answer` |
/// | 320 | 32 | `domain` |
/// | 352 | 20 | `tags.join(",")` |
/// | 372 | 4 | `confidence` as `f32` LE |
/// | 376 | 4 | `ghost_score` as `f32` LE |
/// | 380 | 4 | `use_count` `u32` LE |
///
/// Strings longer than their field are truncated to the longest prefix
/// that fits and ends on a UTF-8 character boundary. Lossy: truncation,
/// `f64 → f32`, and tags containing `,` do not survive. Never panics.
pub fn encode_binary(tile: &EncodedTile) -> [u8; BINARY_SIZE] {
    let mut buf = [0u8; BINARY_SIZE];
    let mut offset = 0;
    write_str(&mut buf, &mut offset, &tile.id, 64);
    write_str(&mut buf, &mut offset, &tile.question, 128);
    write_str(&mut buf, &mut offset, &tile.answer, 128);
    write_str(&mut buf, &mut offset, &tile.domain, 32);
    // tags: comma-separated, 20 bytes
    let tags_str = tile.tags.join(",");
    write_str(&mut buf, &mut offset, &tags_str, 20);
    let conf = tile.confidence as f32;
    buf[offset..offset + 4].copy_from_slice(&conf.to_le_bytes());
    offset += 4;
    let ghost = tile.ghost_score as f32;
    buf[offset..offset + 4].copy_from_slice(&ghost.to_le_bytes());
    offset += 4;
    buf[offset..offset + 4].copy_from_slice(&tile.use_count.to_le_bytes());
    buf
}

/// Decode the layout written by [`encode_binary`].
///
/// Returns `None` if `bytes.len() < 384` or a string field (up to its
/// first NUL) is not valid UTF-8. Bytes beyond 384 are ignored. An empty
/// tags field decodes as `[]`; otherwise it is split on `,`.
pub fn decode_binary(bytes: &[u8]) -> Option<EncodedTile> {
    if bytes.len() < BINARY_SIZE {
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

/// Write `s` into a `max`-byte NUL-padded field, truncated to the longest
/// prefix that fits **and ends on a UTF-8 character boundary**.
fn write_str(buf: &mut [u8], offset: &mut usize, s: &str, max: usize) {
    let bytes = s.as_bytes();
    let mut len = bytes.len().min(max);
    while !s.is_char_boundary(len) {
        len -= 1;
    }
    buf[*offset..*offset + len].copy_from_slice(&bytes[..len]);
    *offset += max;
}

fn read_str(bytes: &[u8], offset: &mut usize, max: usize) -> Option<String> {
    let end = *offset + max;
    if end > bytes.len() {
        return None;
    }
    let slice = &bytes[*offset..end];
    let null_pos = slice.iter().position(|&b| b == 0).unwrap_or(max);
    let s = std::str::from_utf8(&slice[..null_pos]).ok()?.to_string();
    *offset = end;
    Some(s)
}

// ── Base64 Codec ───────────────────────────────────────────────────

/// [`encode_binary`] then standard base64 (RFC 4648 §4 alphabet, `=`
/// padded): always 512 characters. Never panics.
pub fn encode_base64(tile: &EncodedTile) -> String {
    let bytes = encode_binary(tile);
    base64_encode(&bytes)
}

/// Standard-alphabet base64 decode, then [`decode_binary`].
///
/// Trailing `=` are optional. Returns `None` on a character outside
/// `A–Z a–z 0–9 + /` (including whitespace and URL-safe `-_`), on a
/// length that leaves one dangling sextet (`len % 4 == 1` after stripping
/// padding), or when the decoded bytes fail [`decode_binary`].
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

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end_matches('=');
    if s.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let chars: Vec<u8> = s.bytes().collect();
    let len = chars.len();
    // A single leftover sextet cannot encode a whole byte.
    if len % 4 == 1 {
        return None;
    }
    let mut i = 0;
    while i < len {
        let b0 = char_to_b64(chars[i])?;
        i += 1;
        let b1 = char_to_b64(chars[i])?;
        i += 1;
        out.push((b0 << 2) | (b1 >> 4));
        if i < len {
            let b2 = char_to_b64(chars[i])?;
            i += 1;
            out.push((b1 << 4) | (b2 >> 2));
            if i < len {
                let b3 = char_to_b64(chars[i])?;
                i += 1;
                out.push((b2 << 6) | b3);
            }
        }
    }
    Some(out)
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
        let json = encode_json(&tile);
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
        let json = encode_json(&tile);
        assert!(json.contains("\\n"));
        assert!(json.contains("\\t"));
        let back = decode_json(&json).unwrap();
        assert_eq!(back.question, "line1\nline2");
        assert_eq!(back.answer, "tab\there");
    }

    #[test]
    fn test_binary_size() {
        let bytes = encode_binary(&sample_tile());
        assert_eq!(bytes.len(), 384);
    }

    #[test]
    fn test_binary_roundtrip() {
        let tile = sample_tile();
        let bytes = encode_binary(&tile);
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
        let back = decode_binary(&encode_binary(&tile)).unwrap();
        assert_eq!(back.tags, vec!["a", "b", "c"]);
    }

    #[test]
    fn test_binary_too_short() {
        assert!(decode_binary(&[0u8; 100]).is_none());
    }

    #[test]
    fn test_binary_empty_fields() {
        let tile = EncodedTile::new("", "", "", &[], "", 0.0);
        let back = decode_binary(&encode_binary(&tile)).unwrap();
        assert_eq!(back.id, "");
    }

    #[test]
    fn test_base64_roundtrip() {
        let tile = sample_tile();
        let b64 = encode_base64(&tile);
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
        let back = decode_binary(&encode_binary(&tile)).unwrap();
        // f32 precision ~6 digits
        assert!((back.confidence - 0.123456789).abs() < 0.0001);
    }

    #[test]
    fn test_json_with_quotes() {
        let tile = EncodedTile::new("t", "He said \"hello\"", "Yes", &[], "d", 0.5);
        let json = encode_json(&tile);
        let back = decode_json(&json).unwrap();
        assert_eq!(back.question, "He said \"hello\"");
    }

    #[test]
    fn test_binary_use_count() {
        let tile = EncodedTile::new("t", "Q", "A", &[], "d", 0.5);
        let mut t2 = tile.clone();
        t2.use_count = 42;
        let back = decode_binary(&encode_binary(&t2)).unwrap();
        assert_eq!(back.use_count, 42);
    }

    #[test]
    fn test_binary_ghost_score() {
        let mut tile = sample_tile();
        tile.ghost_score = 0.75;
        let back = decode_binary(&encode_binary(&tile)).unwrap();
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
    fn test_long_string_truncation() {
        let long_q = "x".repeat(200);
        let tile = EncodedTile::new("t", &long_q, "A", &[], "d", 0.5);
        let back = decode_binary(&encode_binary(&tile)).unwrap();
        assert_eq!(back.question.len(), 128); // truncated
    }
}
