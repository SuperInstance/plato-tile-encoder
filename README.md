# plato-tile-encoder

Three dependency-free codecs for one question/answer tile type,
`EncodedTile`: compact JSON (lossless), a fixed 384-byte little-endian
binary record (lossless, or refused), and standard base64 of that record
(always 512 characters).

```toml
[dependencies]
plato-tile-encoder = "0.2.0"
```

## Quick start

```rust
use plato_tile_encoder::{decode_binary, decode_json, encode_binary, encode_json, EncodedTile};

// id, question, answer, tags, topic, confidence
let tile = EncodedTile::new("t1", "How deep?", "4.2 m", &["boat"], "nav", 0.9);

// JSON, when something else has to read it. Nothing is lost.
let json = encode_json(&tile).unwrap();
assert_eq!(decode_json(&json).unwrap().answer, "4.2 m");

// Always 384 bytes, when you want records of one size.
let record = encode_binary(&tile).unwrap();
assert_eq!(record.len(), 384);
assert_eq!(decode_binary(&record).unwrap().id, "t1");

// Text that doesn't fit is an error, never cut short.
let long = EncodedTile::new("t2", &"?".repeat(500), "", &[], "nav", 0.9);
assert!(encode_binary(&long).is_err());
```

`cargo run --example record_file` writes records to a file and reads the third one directly.

## Why it exists

How do you move a knowledge tile between processes without pulling in
`serde`, and get a record of known, fixed size? This crate hand-rolls
exactly three formats for exactly one struct. It is deliberately **not**:

- a general JSON library — `decode_json` reads one JSON object for this
  one struct; JSON with a different shape is refused (`None`). Use
  [`serde_json`](https://crates.io/crates/serde_json) for arbitrary JSON;
- a general base64 library — standard alphabet only, no URL-safe
  variant, no streaming. Use [`base64`](https://crates.io/crates/base64);
- a schema-evolution format — the binary layout has no version byte.

## Corrections in the 0.2 line

The 0.2.0 line changes six behaviours; each is pinned by a test in
`tests/codecs.rs`:

1. **The encoders refuse instead of losing data.**
   `encode_json`, `encode_binary` and `encode_base64` return
   `Result<_, EncodeError>`. Before, a long field was silently cut (and
   could become undecodable), a comma inside a tag split it, and a NaN
   confidence produced invalid JSON.
2. **A field that does not fit is refused.** A string longer than its
   binary field is `EncodeError::TooLong`; a field containing NUL, an
   empty tag or a tag containing `,` is `EncodeError::Unstorable`; a
   score that is not a finite `f32` is `EncodeError::NotFinite`.
   Nothing is truncated, ever.
3. **`decode_json` is a strict JSON reader.** It accepts whitespace
   around `:` and inside the object, reads every JSON escape
   (`\\"`, `\\\\`, `\\/`, `\\n`, `\\r`, `\\t`, `\\b`,
   `\\f`, `\\uXXXX` including surrogate pairs), and returns `None`
   for malformed input, a repeated key, a known field of the wrong type,
   trailing text, a `use_count` that is not a whole number in range, or
   a `tags` value that is not an array of strings. Unknown fields are
   ignored.
4. **`decode_binary` needs exactly 384 bytes** and refuses a record
   whose padding is not clean.
5. **`decode_base64` no longer panics** on short input (an unpadded
   length of 1 mod 4).
6. **JSON numbers keep their precision.** Floats are printed with Rust's
   `{:?}` (shortest round-trip form), not rounded to six decimals, so a
   JSON round trip is exact instead of accurate to 5e-7.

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
use_count`. Floats use Rust `{:?}`. Strings escape `"` `\\` `\\n`
`\\r` `\\t` and every other char below U+0020 as `\\u00XX`.

**Invariant (round trip).** For every tile `t` with finite floats,
`decode_json(&encode_json(&t).unwrap())` equals `t` in every field,
floats included. Pinned for control characters, quotes, `]` and `,`
inside tags, and newlines, over 2 000 seeded random tiles.

Encoder contract: `Err(EncodeError::NotFinite)` when `confidence` or
`ghost_score` is not finite.

Decoder contract: `None` when the text is not a JSON object, when
`id`, `question` or `answer` is missing or has the wrong type, when a
key repeats, when anything follows the object, when `use_count` is not a
whole number in `0..=u32::MAX`, or when `tags` is not an array of
strings. Missing optional keys default to `domain = "general"`,
`confidence = 0.5`, `ghost_score = 0.0`, `use_count = 0`,
`tags = []`. A `\\uXXXX` escape that is not a Unicode scalar value is
refused rather than replaced.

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

64 + 128 + 128 + 32 + 20 + 4 + 4 + 4 = 384. **Nothing is truncated.** A
string longer than its field is refused with `EncodeError::TooLong`; a
field containing NUL, an empty tag, or a tag containing `,` is refused
with `EncodeError::Unstorable`; a score that is not a finite `f32` is
refused with `EncodeError::NotFinite`. Decoding reads each field up to
its first NUL and refuses the record if any byte after that NUL is
non-zero.

**Invariant (fixed point).** If every string fits its field, contains no
NUL, no tag is empty or contains `,`, and the floats are exactly
representable as `f32`, then
`decode_binary(&encode_binary(&t).unwrap()) == Some(t)`. Outside those
conditions the encoder refuses rather than losing data.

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

let json = encode_json(&t).unwrap();
assert_eq!(
    json,
    r#"{"id":"t1","question":"Q","answer":"A","tags":["math","geo"],"domain":"math","confidence":0.9,"ghost_score":0.0,"use_count":0}"#
);
assert_eq!(decode_json(&json).unwrap().tags, vec!["math", "geo"]);

let bin = encode_binary(&t).unwrap();
assert_eq!(bin.len(), 384);
let back = decode_binary(&bin).unwrap();
assert_eq!(back.id, "t1");
assert!((back.confidence - 0.9).abs() < 1e-7); // f32 rounding

let b64 = encode_base64(&t).unwrap();
assert_eq!(b64.len(), 512);
assert!(b64.starts_with("dDEA"));
assert_eq!(decode_base64(&b64).unwrap().question, "Q");

// A field that does not fit is refused, never cut.
let long = EncodedTile::new("t", &"é".repeat(100), "A", &[], "d", 0.5);
assert!(encode_binary(&long).is_err());

// Refusals are an error or None, never a panic.
assert!(decode_base64("A").is_none());
assert!(decode_binary(&[0u8; 100]).is_none());
assert!(decode_json(r#"{"id": "x","question":"q","answer":"a"}"#).is_some());
```

## API guide

No function in this crate panics. Decoders return `Option`, encoders
return `Result`.

| Signature | Failure mode |
|---|---|
| `EncodedTile::new(id: &str, q: &str, a: &str, tags: &[&str], domain: &str, conf: f64) -> EncodedTile` | none; clamps `conf` |
| `encode_json(tile: &EncodedTile) -> Result<String, EncodeError>` | `Err(NotFinite)`: confidence or ghost_score is not finite |
| `decode_json(s: &str) -> Option<EncodedTile>` | `None`: not a JSON object, missing or wrongly typed `id`/`question`/`answer`, repeated key, trailing text, `use_count` not a whole number in range, `tags` not an array of strings |
| `encode_binary(tile: &EncodedTile) -> Result<[u8; 384], EncodeError>` | `Err(TooLong)`, `Err(Unstorable)`, `Err(NotFinite)`; nothing is truncated |
| `decode_binary(bytes: &[u8]) -> Option<EncodedTile>` | `None`: `len != 384`, a field is invalid UTF-8, bytes after a field's first NUL, a score is not finite |
| `encode_base64(tile: &EncodedTile) -> Result<String, EncodeError>` | the same refusals as `encode_binary`; 512 characters on success |
| `decode_base64(s: &str) -> Option<EncodedTile>` | `None`: non-alphabet character, `len % 4 == 1` after stripping `=`, or `decode_binary` fails |

`EncodedTile` derives `Debug`, `Clone`, `PartialEq`. All operations are
O(total string length).

## Honest limitations

- The binary record keeps `confidence` and `ghost_score` as `f32`, so
  those two lose precision there. That is a property of the 384-byte
  layout, not of the codec.
- No version or magic byte in the binary record; a 384-byte buffer of
  anything that happens to be valid UTF-8 decodes "successfully".
- `decode_json` reads one struct, not arbitrary JSON: there are no
  `serde` derives and no nested objects are returned.
- A NaN or infinite confidence cannot be encoded at all — there is no
  JSON representation the crate will write for it.

Errors corrected in 0.1.1 (each pinned in `tests/textbook_invariants.rs`):
`decode_base64` panicked (out-of-bounds index) on inputs whose unpadded
length is ≡ 1 mod 4; binary truncation split multi-byte UTF-8
characters so the tile became undecodable; JSON `\\uXXXX` escapes (which
the encoder itself writes for control characters) decoded as literal
hex digits; tag strings lost their escapes and a `]` inside a tag ended
the array; the layout doc gave the tags field as 24 bytes (it is 20).

## Not this? Look next

- Need to parse arbitrary JSON or derive codecs for your own structs?
  Use [`serde_json`](https://crates.io/crates/serde_json) — this crate
  reads one JSON object for one struct.
- Need dependency tracking between tiles once decoded? Use
  [plato-tile-cascade](https://github.com/SuperInstance/plato-tile-cascade).
- Need to split a long answer into several tiles instead of having it
  refused for not fitting the 128-byte binary field? Use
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
- **A lossless predicate.** Add `fn binary_is_lossless(t: &EncodedTile)
  -> bool` that returns `true` iff the fixed-point invariant's
  conditions hold; pin with one passing and one failing case per field.
- **Schema tags.** Add a codec that names its fields, for callers that
  cannot rely on the fixed order. Pin: a tag-ordered record decodes to
  the same tile.

## References

- Josefsson, S. (2006). *RFC 4648: The Base16, Base32, and Base64 Data
  Encodings*, §4.
- Bray, T., ed. (2017). *RFC 8259: The JavaScript Object Notation (JSON)
  Data Interchange Format*, §7 (string escapes).
- The Unicode Consortium. *The Unicode Standard*, §3.9 (UTF-8,
  scalar values).

MIT licensed. No dependencies. Declared `rust-version = "1.75"`.
