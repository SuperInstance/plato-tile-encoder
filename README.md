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
plato-tile-encoder = "0.1"
```

Zero external dependencies. Works with `cargo 1.75+`.

[GitHub](https://github.com/SuperInstance/plato-tile-encoder)
