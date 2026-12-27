# plato-tile-encoder

Three dependency-free codecs for one question/answer tile type,
`EncodedTile`: compact JSON (lossless up to six decimal places), a fixed
384-byte little-endian binary record (lossy: truncating), and standard
base64 of that record (always 512 characters).

```toml
[dependencies]
plato-tile-encoder = "0.1.1"
```

## Why it exists

How do you move a knowledge tile between processes without pulling in
`serde`, and get a record of known, fixed size? This crate hand-rolls
exactly three formats for exactly one struct. It is deliberately **not**:

- a general JSON library — `decode_json` reads this crate's own compact
  output; JSON with whitespace around `:` or a different shape is
  refused (`None`). Use [`serde_json`](https://crates.io/crates/serde_json)
  for arbitrary JSON;
- a general base64 library — standard alphabet only, no URL-safe
  variant, no streaming. Use [`base64`](https://crates.io/crates/base64);
- a schema-evolution format — the binary layout has no version byte.

## Theory

### The value

```text
EncodedTile { id, question, answer: String, tags: Vec<String>,
              domain: String, confidence, ghost_score: f64, use_count: u32 }
```

`EncodedTile::new` clamps `confidence` into `[0, 1]` (NaN stays NaN) and
zeroes `ghost_score` and `use_count`. Direct field writes are unchecked.

### JSON codec

`encode_json` writes one line, no whitespace, keys in the fixed order
`id, question, answer, tags, domain, confidence, ghost_score,
use_count`. Floats use Rust `{:.6}`. Strings escape `"` `\` `\n` `\r`
`\t` and every other char below U+0020 as `\u00XX`.

**Invariant (round trip).** For every tile `t` with finite floats,
`decode_json(&encode_json(&t))` equals `t` in all string, tag and
`use_count` fields, and in each float to within 5·10⁻⁷ (rounding to six
decimals). Pinned for control characters, quotes, `]` and `,` inside
tags, and newlines.

**Why the key search is sound on its own output.** Inside an encoded
string every `"` is preceded by `\`. The search pattern `"key":` needs a
quote preceded by a letter, so it can only match a real key.

Decoder contract: `None` if `id`, `question` or `answer` is missing,
unterminated, or contains a bad escape. Missing optional keys default to
`domain = "general"`, `confidence = 0.5`, `ghost_score = 0.0`,
`use_count = 0`, `tags = []`. `use_count` is parsed as `f64` then cast
`as u32`, which saturates (negative → 0). `\uXXXX` that is not a Unicode
scalar value (a lone surrogate) decodes as U+FFFD.

### Binary codec (384 bytes)

| offset | bytes | field |
|---|---|---|
| 0 | 64 | `id`, UTF-8, NUL-padded |
| 64 | 128 | `question` |
| 192 | 128 | `answer` |
| 320 | 32 | `domain` |
| 352 | 20 | `tags.join(",")` |
| 372 | 4 | `confidence` as `f32` LE |
| 376 | 4 | `ghost_score` as `f32` LE |
| 380 | 4 | `use_count` `u32` LE |

64 + 128 + 128 + 32 + 20 + 4 + 4 + 4 = 384. A string longer than its
field is cut to the longest prefix that fits **and ends on a UTF-8
character boundary**, so the decoder always gets valid UTF-8 back.
Decoding reads each field up to its first NUL.

**Invariant (fixed-point).** If every string fits its field, contains no
NUL, no tag is empty or contains `,`, and the floats are exactly representable as `f32`, then
`decode_binary(&encode_binary(&t)) == Some(t)`. Outside those
conditions the record is lossy by design.

### Base64 codec

RFC 4648 §4 standard alphabet with `=` padding. 384 bytes encode to
384/3·4 = **512** characters, no padding needed. Decoding accepts
missing trailing `=` and rejects any other character (whitespace,
`-`, `_`) and any length with one dangling sextet.

## Worked example

`"t1"` is the bytes `0x74 0x31`, followed by NUL padding; the first
three record bytes `74 31 00` in base64 are `dDEA` (011101 000011
000100 000000 → `d D E A`).

```rust
use plato_tile_encoder::*;

let t = EncodedTile::new("t1", "Q", "A", &["math", "geo"], "math", 0.9);

let json = encode_json(&t);
assert_eq!(
    json,
    r#"{"id":"t1","question":"Q","answer":"A","tags":["math","geo"],"domain":"math","confidence":0.900000,"ghost_score":0.000000,"use_count":0}"#
);
assert_eq!(decode_json(&json).unwrap().tags, vec!["math", "geo"]);

let bin = encode_binary(&t);
assert_eq!(bin.len(), 384);
let back = decode_binary(&bin).unwrap();
assert_eq!(back.id, "t1");
assert!((back.confidence - 0.9).abs() < 1e-7); // f32 rounding

let b64 = encode_base64(&t);
assert_eq!(b64.len(), 512);
assert!(b64.starts_with("dDEA"));
assert_eq!(decode_base64(&b64).unwrap().question, "Q");

// Truncation: 100 × "é" is 200 bytes; the 128-byte field keeps 64 chars.
let long = EncodedTile::new("t", &"é".repeat(100), "A", &[], "d", 0.5);
assert_eq!(decode_binary(&encode_binary(&long)).unwrap().question.chars().count(), 64);

// Refusals are None, never panics.
assert!(decode_base64("A").is_none());
assert!(decode_binary(&[0u8; 100]).is_none());
assert!(decode_json(r#"{"id": "x","question":"q","answer":"a"}"#).is_none());
```

## API guide

No function in this crate panics. All decoders return `Option`.

| Signature | Failure mode |
|---|---|
| `EncodedTile::new(id: &str, q: &str, a: &str, tags: &[&str], domain: &str, conf: f64) -> EncodedTile` | none; clamps `conf` |
| `encode_json(tile: &EncodedTile) -> String` | none |
| `decode_json(s: &str) -> Option<EncodedTile>` | `None`: missing/unterminated/bad-escape `id`, `question`, `answer`; whitespace before a value |
| `encode_binary(tile: &EncodedTile) -> [u8; 384]` | none; truncates |
| `decode_binary(bytes: &[u8]) -> Option<EncodedTile>` | `None`: `len < 384`, or a field is invalid UTF-8; bytes past 384 ignored |
| `encode_base64(tile: &EncodedTile) -> String` | none; 512 chars |
| `decode_base64(s: &str) -> Option<EncodedTile>` | `None`: non-alphabet char, `len % 4 == 1` after stripping `=`, or `decode_binary` fails |

`EncodedTile` derives `Debug`, `Clone`, `PartialEq`. All operations are
O(total string length).

## Honest limitations

- Binary is lossy: 64/128/128/32-byte string fields, a 20-byte tags
  field (tags cut mid-word, tags containing `,` split), `f64 → f32`,
  strings truncated at the first NUL.
- No version or magic byte in the binary record; a 384-byte buffer of
  anything that happens to be valid UTF-8 decodes "successfully".
- `decode_json` is not a JSON parser: whitespace, reordered nesting,
  or the same key appearing earlier in an unrelated position (in foreign
  JSON) can mislead it. Non-finite floats encode as `NaN`/`inf`, which
  is not valid JSON (the decoder accepts them back).
- Earlier documentation claimed compatibility with a
  "plato-tile-bridge C struct format"; this crate contains no such
  definition to check against, so the claim was removed.

Errors corrected in 0.1.1 (each pinned in `tests/textbook_invariants.rs`):
`decode_base64` panicked (out-of-bounds index) on inputs whose unpadded
length is ≡ 1 mod 4; binary truncation split multi-byte UTF-8
characters so the tile became undecodable; JSON `\uXXXX` escapes (which
the encoder itself writes for control characters) decoded as literal
hex digits; tag strings lost their escapes and a `]` inside a tag ended
the array; the layout doc gave the tags field as 24 bytes (it is 20).

## Not this? Look next

- Need to parse arbitrary JSON or derive codecs for your own structs?
  Use [`serde_json`](https://crates.io/crates/serde_json) — this crate
  reads only its own compact output for one struct.
- Need dependency tracking between tiles once decoded? Use
  [plato-tile-cascade](https://github.com/SuperInstance/plato-tile-cascade).
- Need to split a long answer into several tiles instead of truncating
  it to 128 bytes? Use
  [plato-tile-split](https://github.com/SuperInstance/plato-tile-split)
  before encoding.
- Need bulk import/export of many tiles? Use
  [plato-tile-batch](https://github.com/SuperInstance/plato-tile-batch).

## Goes with

Recipe: split long text with
[plato-tile-split](https://github.com/SuperInstance/plato-tile-split)
so each piece fits the 128-byte binary fields → build `EncodedTile`s →
`encode_base64` (a 512-char `String`) for text transports or
`encode_binary` (`[u8; 384]`) for fixed-slot storage → on receipt
`decode_*` → feed `tile.id` (`&str`) into
[plato-tile-cascade](https://github.com/SuperInstance/plato-tile-cascade)
`add_dependency` / `update_tile`. Filtering scored tile streams:
[plato-filter](https://github.com/SuperInstance/plato-filter).

## Help improve / expand

- **Versioned binary.** Add `encode_binary_v2` with a magic + version
  header in a new function (keep the 384-byte format unchanged). Done
  when a test shows `decode_binary_v2` rejects a v1 record and accepts
  its own output.
- **Truncation report.** Add `fn binary_is_lossless(t: &EncodedTile)
  -> bool` that returns `true` iff the fixed-point invariant's
  conditions hold; pin with one passing and one failing case per field.
- **Whitespace-tolerant JSON.** Allow optional ASCII whitespace after
  `:` in `extract_str`/`extract_f64`/`extract_str_array`; pin that a
  pretty-printed version of the README JSON decodes to the same tile.

## References

- Josefsson, S. (2006). *RFC 4648: The Base16, Base32, and Base64 Data
  Encodings*, §4.
- Bray, T., ed. (2017). *RFC 8259: The JavaScript Object Notation (JSON)
  Data Interchange Format*, §7 (string escapes).
- The Unicode Consortium. *The Unicode Standard*, §3.9 (UTF-8,
  scalar values).

MIT licensed. No dependencies. Declared `rust-version = "1.75"`.
