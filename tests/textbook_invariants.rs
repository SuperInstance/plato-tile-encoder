//! Invariants stated in the README, plus regression pins for corrected errors.
//!
//! The 0.2.0 line changes the encoder API (`Result` instead of a silently
//! truncating return) and the JSON decoder. Five assertions here pinned the
//! 0.1.1 behaviour and were rewritten to the 0.2.0 derivation:
//!
//! - `binary_truncation_respects_utf8_boundaries` ->
//!   `binary_refuses_a_field_that_does_not_fit`
//! - `json_is_lossless_up_to_six_decimals` -> `json_is_lossless`
//! - `worked_example_exact_strings` -> `worked_example_exact_strings_0_2`
//! - `json_defaults_for_missing_optional_keys` ->
//!   `json_defaults_and_ordinary_whitespace`
//! - `binary_tags_are_lossy` -> `binary_refuses_unstorable_tags`

use plato_tile_encoder::*;

fn tile() -> EncodedTile {
    EncodedTile::new("t1", "Q", "A", &["math", "geo"], "math", 0.9)
}

/// Regression: `base64_decode` indexed past the end when the unpadded
/// length was ≡ 1 (mod 4) — `decode_base64("A")` panicked.
#[test]
fn base64_dangling_sextet_is_none_not_panic() {
    assert!(decode_base64("A").is_none());
    assert!(decode_base64("AAAAA").is_none());
    let mut s = encode_base64(&tile()).unwrap();
    s.push('A');
    assert!(decode_base64(&s).is_none());
}

/// Correction in the 0.2 line: nothing is truncated. A field that does not
/// fit its binary field is refused with `EncodeError::TooLong`. (Was
/// `binary_truncation_respects_utf8_boundaries`, which pinned the 0.1.1
/// truncation.)
#[test]
fn binary_refuses_a_field_that_does_not_fit() {
    let q = "é".repeat(100); // 200 bytes, the field holds 128
    let t = EncodedTile::new("t", &q, "A", &[], "d", 0.5);
    assert_eq!(encode_binary(&t), Err(EncodeError::TooLong("question")));

    let id = format!("{}€", "x".repeat(62)); // 62 + 3 bytes > 64
    let t = EncodedTile::new(&id, "Q", "A", &[], "d", 0.5);
    assert_eq!(encode_binary(&t), Err(EncodeError::TooLong("id")));

    // The record is still exactly 384 bytes when it is accepted.
    assert_eq!(encode_binary(&tile()).unwrap().len(), 384);
}

/// Regression: `\uXXXX` escapes written by `encode_json` for control
/// characters were decoded as the literal hex digits.
#[test]
fn json_control_chars_round_trip() {
    let t = EncodedTile::new("a\u{1}b", "q\u{1f}", "\u{0}", &[], "d", 0.5);
    let back = decode_json(&encode_json(&t).unwrap()).unwrap();
    assert_eq!(back.id, "a\u{1}b");
    assert_eq!(back.question, "q\u{1f}");
    assert_eq!(back.answer, "\u{0}");
}

/// Regression: tag strings lost escapes (`\n` became `n`) and a `]` inside
/// a tag ended the array early.
#[test]
fn json_tags_with_escapes_and_brackets_round_trip() {
    let t = EncodedTile::new("t", "Q", "A", &["a\nb", "x]y", "q\"z", "c,d"], "d", 0.5);
    let back = decode_json(&encode_json(&t).unwrap()).unwrap();
    assert_eq!(back.tags, t.tags);
}

/// Regression (doc): the layout comment said tags occupy 24 bytes, which
/// would sum to 388. The real field is 20 bytes at offset 352.
#[test]
fn binary_layout_offsets() {
    let mut t = EncodedTile::new("I", "Q", "A", &["T"], "D", 1.0);
    t.ghost_score = 2.0;
    t.use_count = 0x0403_0201;
    let b = encode_binary(&t).unwrap();
    assert_eq!(b.len(), 384);
    assert_eq!(b[0], b'I');
    assert_eq!(b[64], b'Q');
    assert_eq!(b[192], b'A');
    assert_eq!(b[320], b'D');
    assert_eq!(b[352], b'T');
    assert_eq!(&b[372..376], &1.0f32.to_le_bytes());
    assert_eq!(&b[376..380], &2.0f32.to_le_bytes());
    assert_eq!(&b[380..384], &[1, 2, 3, 4]);
}

/// Correction in the 0.2 line: floats are printed with the shortest
/// round-tripping form, so the JSON round trip is exact rather than
/// accurate to 5e-7. (Was `json_is_lossless_up_to_six_decimals`.)
#[test]
fn json_is_lossless() {
    let mut t = EncodedTile::new("id", "q", "a", &["x"], "dom", 0.123_456_789);
    t.ghost_score = -3.25;
    t.use_count = 7;
    let back = decode_json(&encode_json(&t).unwrap()).unwrap();
    assert_eq!(
        (back.id, back.question, back.answer),
        ("id".into(), "q".into(), "a".into())
    );
    assert_eq!(back.confidence, 0.123_456_789);
    assert_eq!(back.ghost_score, -3.25);
    assert_eq!(back.use_count, 7);
}

/// Correction in the 0.2 line: the encoded JSON prints the floats at full
/// precision, so the exact string is the 0.2 spelling. (Was
/// `worked_example_exact_strings`, which pinned the six-decimal form.)
#[test]
fn worked_example_exact_strings_0_2() {
    let t = EncodedTile::new("t1", "Q", "A", &["math", "geo"], "math", 0.9);
    assert_eq!(
        encode_json(&t).unwrap(),
        r#"{"id":"t1","question":"Q","answer":"A","tags":["math","geo"],"domain":"math","confidence":0.9,"ghost_score":0.0,"use_count":0}"#
    );
    let b64 = encode_base64(&t).unwrap();
    assert_eq!(b64.len(), 512);
    assert!(b64.starts_with("dDE")); // "t1" → base64 "dDE"
}

/// Correction in the 0.2 line: `decode_json` is a strict JSON reader, so
/// whitespace around the colon is read rather than refused. (Was
/// `json_defaults_for_missing_optional_keys`, which pinned the refusal.)
#[test]
fn json_defaults_and_ordinary_whitespace() {
    let t = decode_json(r#"{"id":"x","question":"q","answer":"a"}"#).unwrap();
    assert_eq!(t.domain, "general");
    assert_eq!(t.confidence, 0.5);
    assert!(t.tags.is_empty());
    // Whitespace after the colon is ordinary JSON and is read.
    let t = decode_json(r#"{"id": "x","question":"q","answer":"a"}"#).unwrap();
    assert_eq!(t.id, "x");
    // Unterminated string.
    assert!(decode_json(r#"{"id":"x""#).is_none());
}

/// Correction in the 0.2 line: tags are not split and not cut. A tag
/// containing a comma, or a tag list that does not fit the 20-byte field,
/// is refused. (Was `binary_tags_are_lossy`.)
#[test]
fn binary_refuses_unstorable_tags() {
    let t = EncodedTile::new("t", "Q", "A", &["c,d"], "d", 0.5);
    assert_eq!(encode_binary(&t), Err(EncodeError::Unstorable("tags")));
    let long = EncodedTile::new("t", "Q", "A", &["abcdefghij", "klmnopqrst"], "d", 0.5);
    // "abcdefghij,klmnopqrst" is 21 bytes; the field holds 20.
    assert_eq!(encode_binary(&long), Err(EncodeError::TooLong("tags")));
}

#[test]
fn base64_rejects_non_standard_alphabet() {
    let s = encode_base64(&tile()).unwrap();
    assert!(decode_base64(&s.replace('A', "-")).is_none() || !s.contains('A'));
    assert!(decode_base64(&format!(" {s}")).is_none());
}

#[test]
fn binary_fixed_point_when_conditions_hold() {
    let mut t = EncodedTile::new("id-é", "q?", "a!", &["x", "yz"], "dom", 0.5);
    t.ghost_score = -1.25;
    t.use_count = u32::MAX;
    assert_eq!(decode_binary(&encode_binary(&t).unwrap()), Some(t.clone()));
    assert_eq!(decode_base64(&encode_base64(&t).unwrap()), Some(t));
}
