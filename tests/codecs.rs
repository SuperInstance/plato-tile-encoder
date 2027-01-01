//! Round trips over random tiles (fixed seed) and malformed input.
use plato_tile_encoder::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
    fn text(&mut self, max: u64) -> String {
        const C: [char; 14] = [
            'a', 'b', ' ', '"', '\\', ']', '[', ',', '\n', '\u{1}', '\u{8}', 'é', '☃', '🦀',
        ];
        (0..self.next(max))
            .map(|_| C[self.next(C.len() as u64) as usize])
            .collect()
    }
}

fn same(a: &EncodedTile, b: &EncodedTile) -> bool {
    (
        &a.id,
        &a.question,
        &a.answer,
        &a.tags,
        &a.domain,
        a.use_count,
    ) == (
        &b.id,
        &b.question,
        &b.answer,
        &b.tags,
        &b.domain,
        b.use_count,
    )
}

#[test]
fn json_round_trip() {
    let mut r = Rng(1);
    for _ in 0..2000 {
        let mut t = EncodedTile::new("", "", "", &[], "", r.next(1000) as f64 / 997.0);
        (t.id, t.question, t.answer, t.domain) = (r.text(8), r.text(20), r.text(20), r.text(8));
        t.tags = (0..r.next(4)).map(|_| r.text(6)).collect();
        t.ghost_score = r.next(1000) as f64 * 1.0e-9;
        let j = encode_json(&t).unwrap();
        let back = decode_json(&j).expect("decodes");
        assert!(same(&t, &back), "{j}");
        assert_eq!(
            (t.confidence, t.ghost_score),
            (back.confidence, back.ghost_score)
        );
    }
}

#[test]
fn binary_refuses_what_it_cannot_hold_and_keeps_the_rest() {
    let mut r = Rng(2);
    let (mut kept, mut refused) = (0, 0);
    for _ in 0..3000 {
        let mut t = EncodedTile::new("", "", "", &[], "", 0.5);
        (t.id, t.question, t.answer, t.domain) = (r.text(40), r.text(80), r.text(80), r.text(20));
        t.tags = (0..r.next(3)).map(|_| r.text(8)).collect();
        match encode_binary(&t) {
            Ok(bytes) => {
                kept += 1;
                assert!(same(&t, &decode_binary(&bytes).expect("decodes")));
                let b64 = encode_base64(&t).unwrap();
                assert!(same(&t, &decode_base64(&b64).expect("decodes")));
            }
            Err(_) => refused += 1,
        }
    }
    assert!(kept > 100 && refused > 100, "{kept} {refused}");
}

#[test]
fn malformed_input_is_rejected() {
    for s in ["A", "AAAAA", "A===", "=AAA", "AA=A", "@@@@"] {
        assert!(decode_base64(s).is_none(), "{s}");
    }
    for s in [
        r#"{"id":"a","question":"q","answer":"a"#,
        r#"{"id":"a","question":"q","answer":"a","use_count":-1}"#,
        r#"{"id":"a","question":"q","answer":"a","confidence":NaN}"#,
        r#"{"id":"a","question":"q","answer":"a","tags":[1]}"#,
        r#"{"id":"a","id":"b","question":"q","answer":"a"}"#,
        r#"{"id":"a","question":"q","answer":"a"} x"#,
    ] {
        assert!(decode_json(s).is_none(), "{s}");
    }
    let deep = "[".repeat(1_000_000);
    assert!(decode_json(&format!(r#"{{"x":{deep}"#)).is_none());
}

#[test]
fn ordinary_json_is_read() {
    let t = decode_json(
        "{ \"id\": \"a\", \"question\": \"\\u0041\\ud83e\\udd80\\/\", \"answer\": \"x\", \"extra\": {\"id\": [true, null, 1e3]} }",
    )
    .unwrap();
    assert_eq!((t.id.as_str(), t.question.as_str()), ("a", "A🦀/"));
    let mut t = EncodedTile::new("a", "q", "a", &[], "d", f64::NAN);
    assert!(encode_json(&t).is_err() && encode_binary(&t).is_err());
    t.confidence = 1.0;
    t.tags = vec!["a,b".into()];
    assert!(encode_binary(&t).is_err());
}
