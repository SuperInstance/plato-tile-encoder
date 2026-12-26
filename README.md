# plato-tile-encoder

Tile serialization codecs - JSON, 384-byte binary, and base64 encoding

Part of the [PLATO framework](https://github.com/SuperInstance) - 72 crates for deterministic AI knowledge management.

## Tile Pipeline

This crate fits into the PLATO tile lifecycle:

`validate` -> `score` -> `store` -> `search` -> `rank` -> `prompt` -> `inference`

## Usage

Add to `Cargo.toml`:

```toml
[dependencies]
plato-tile-encoder = "0.2"
```

Encoders return an error for what they cannot store (the binary record holds id 64, question 128, answer 128, domain 32 and tags 20 bytes); nothing is truncated.

Zero external dependencies. Works with `cargo 1.75+`.

[GitHub](https://github.com/SuperInstance/plato-tile-encoder)
