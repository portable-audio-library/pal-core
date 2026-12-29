# Contributing to `pal-core`

Thank you for contributing to `pal-core`! This guide covers our development workflow, format stability policy, and licensing terms.

## Binary Format Stability Policy

`.pal` files rely on a strict binary contract documented in [FORMAT.md](FORMAT.md).

**Any change to the 24-byte `PAL2` footer layout, field offsets, byte ordering, or serialized CBOR schema (`Metadata` / `Track` keys, types, or omission rules) requires bumping the format version (`pal_core::VERSION`) and updating [FORMAT.md](FORMAT.md).**

- Non-breaking additions for custom per-track fields should use `Track`'s `extra` map instead of modifying top-level struct fields.
- Keep `serde` attributes (`#[serde(skip_serializing_if = ...)]`, `#[serde(default, ...)]`, and field names) intact for version `1`.
- Avoid adding heavy dependencies (e.g., compression crates or async runtimes) to keep `pal-core` lightweight and embeddable.

## Development Workflow

1. Fork or branch from the main branch.
2. Keep changes focused and well-documented with rustdoc comments (`///`) for public items and brief inline comments (`//`) for non-obvious binary or I/O logic.
3. Run the full verification suite before opening a pull request:

```sh
cargo test
cargo clippy --all-targets
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```

All three commands must pass with zero errors and zero warnings.

### Documentation Tests

- Doc-tests should be self-contained and run purely in memory (for example using `std::io::Cursor<Vec<u8>>`).
- Do not read from or write to the local filesystem in doc-tests.

### Code Style

- Follow standard `rustfmt` formatting (`cargo fmt --check`).
- Derive standard traits (`Debug`, `Clone`, `PartialEq`, `Eq`, etc.) on public types where applicable.
- Keep public API changes backwards-compatible unless paired with a breaking version bump.

## License & Contribution Terms

`pal-core` is licensed under the **GNU General Public License v3.0 only** (`GPL-3.0-only`). By submitting a contribution, you agree that your contribution will be licensed under the same `GPL-3.0-only` terms as this project. See [LICENSE](LICENSE) for the full text.

## Code of Conduct

All contributors are expected to follow our [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
