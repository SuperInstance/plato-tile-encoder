# Changelog

## 0.2.0

Breaking:

- `encode_json`, `encode_binary` and `encode_base64` return `Result<_, EncodeError>`. Before, long fields were silently cut (and could become undecodable), commas in tags split them, and NaN produced invalid JSON.
- `decode_json` is now a strict JSON reader: it accepts whitespace and all escapes, and returns `None` for malformed or wrongly typed input.
- `decode_binary` needs exactly 384 bytes.

Fixed:

- `decode_base64` panicked on some short input.
- Control characters and `]` inside tags did not survive a JSON round trip.
- JSON numbers were rounded to six places.
