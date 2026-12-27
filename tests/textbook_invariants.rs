//! Invariants stated in the README, plus regression pins for corrected errors.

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
    let mut s = encode_base64(&tile());
    s.push('A');
    assert!(decode_base64(&s).is_none());
}

/// Regression: binary truncation cut multi-byte UTF-8 characters in half,
/// so the decoder then rejected the whole tile.
#[test]
fn binary_truncation_respects_utf8_boundaries() {
    let q = "é".repeat(100); // 200 bytes, field holds 128
    let t = EncodedTile::new("t", &q, "A", &[], "d", 0.5);
    let back = decode_binary(&encode_binary(&t)).expect("valid UTF-8 after truncation");
    assert_eq!(back.question, "é".repeat(64));
    let id = format!("{}€", "x".repeat(62)); // 62 + 3 bytes > 64
    let t = EncodedTile::new(&id, "Q", "A", &[], "d", 0.5);
    assert_eq!(
        decode_binary(&encode_binary(&t)).unwrap().id,
        "x".repeat(62)
    );
}

/// Regression: `\uXXXX` escapes written by `encode_json` for control
/// characters were decoded as the literal hex digits.
#[test]
fn json_control_chars_round_trip() {
    let t = EncodedTile::new("a\u{1}b", "q\u{1f}", "\u{0}", &[], "d", 0.5);
    let back = decode_json(&encode_json(&t)).unwrap();
    assert_eq!(back.id, "a\u{1}b");
    assert_eq!(back.question, "q\u{1f}");
    assert_eq!(back.answer, "\u{0}");
}

/// Regression: tag strings lost escapes (`\n` became `n`) and a `]` inside
/// a tag ended the array early.
#[test]
fn json_tags_with_escapes_and_brackets_round_trip() {
    let t = EncodedTile::new("t", "Q", "A", &["a\nb", "x]y", "q\"z", "c,d"], "d", 0.5);
    let back = decode_json(&encode_json(&t)).unwrap();
    assert_eq!(back.tags, t.tags);
}

/// Regression (doc): the layout comment said tags occupy 24 bytes, which
/// would sum to 388. The real field is 20 bytes at offset 352.
#[test]
fn binary_layout_offsets() {
    let mut t = EncodedTile::new("I", "Q", "A", &["T"], "D", 1.0);
    t.ghost_score = 2.0;
    t.use_count = 0x0403_0201;
    let b = encode_binary(&t);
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

#[test]
fn json_is_lossless_up_to_six_decimals() {
    let mut t = EncodedTile::new("id", "q", "a", &["x"], "dom", 0.123_456_789);
    t.ghost_score = -3.25;
    t.use_count = 7;
    let back = decode_json(&encode_json(&t)).unwrap();
    assert_eq!(
        (back.id, back.question, back.answer),
        ("id".into(), "q".into(), "a".into())
    );
    assert!((back.confidence - 0.123_456_789).abs() < 5e-7);
    assert_eq!(back.ghost_score, -3.25);
    assert_eq!(back.use_count, 7);
}

#[test]
fn worked_example_exact_strings() {
    let t = EncodedTile::new("t1", "Q", "A", &["math", "geo"], "math", 0.9);
    assert_eq!(
        encode_json(&t),
        r#"{"id":"t1","question":"Q","answer":"A","tags":["math","geo"],"domain":"math","confidence":0.900000,"ghost_score":0.000000,"use_count":0}"#
    );
    let b64 = encode_base64(&t);
    assert_eq!(b64.len(), 512);
    assert!(b64.starts_with("dDE")); // "t1" → base64 "dDE"
}

#[test]
fn json_defaults_for_missing_optional_keys() {
    let t = decode_json(r#"{"id":"x","question":"q","answer":"a"}"#).unwrap();
    assert_eq!(t.domain, "general");
    assert_eq!(t.confidence, 0.5);
    assert!(t.tags.is_empty());
    // Whitespace after the colon is not accepted.
    assert!(decode_json(r#"{"id": "x","question":"q","answer":"a"}"#).is_none());
    // Unterminated string.
    assert!(decode_json(r#"{"id":"x"#).is_none());
}

#[test]
fn binary_tags_are_lossy() {
    let t = EncodedTile::new("t", "Q", "A", &["c,d"], "d", 0.5);
    assert_eq!(
        decode_binary(&encode_binary(&t)).unwrap().tags,
        vec!["c", "d"]
    );
    let long = EncodedTile::new("t", "Q", "A", &["abcdefghij", "klmnopqrst"], "d", 0.5);
    // "abcdefghij,klmnopqrst" is 21 bytes; the field keeps 20.
    assert_eq!(
        decode_binary(&encode_binary(&long)).unwrap().tags,
        vec!["abcdefghij", "klmnopqrs"]
    );
}

#[test]
fn base64_rejects_non_standard_alphabet() {
    let s = encode_base64(&tile());
    assert!(decode_base64(&s.replace('A', "-")).is_none() || !s.contains('A'));
    assert!(decode_base64(&format!(" {s}")).is_none());
}

#[test]
fn binary_fixed_point_when_conditions_hold() {
    let mut t = EncodedTile::new("id-é", "q?", "a!", &["x", "yz"], "dom", 0.5);
    t.ghost_score = -1.25;
    t.use_count = u32::MAX;
    assert_eq!(decode_binary(&encode_binary(&t)), Some(t.clone()));
    assert_eq!(decode_base64(&encode_base64(&t)), Some(t));
}
