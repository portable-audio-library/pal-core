# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Initial `pal-core` library (`0.1.0`) for reading and writing `.pal` audio archive files.
- `PAL2` 24-byte little-endian footer (`pal_core::footer::Footer`) with `index_offset`, `index_length`, `version`, `flags`, 2 reserved bytes, and `b"PAL2"` magic bytes.
- CBOR-serialized metadata index via `ciborium` supporting `Metadata` (`name`, `description`, `tracks`, and optional `playlists`) and `Track` (`index`, `length`, `title`, optional `artist`, optional `album`, and `extra` CBOR map).
- Playlist support on `Metadata` mapping playlist names to ordered track indices (`playlists`, `playlist`, `playlist_mut`, `playlist_tracks`, `set_playlists`, `push_playlist`, `push_to_playlist`, `remove_playlist`). The `playlists` field is omitted from CBOR when empty and defaults to an empty `BTreeMap` on deserialization for backwards compatibility.
- `PalWriter` for streaming raw audio blobs into a `.pal` archive with automatic tag probing (`title`, `artist`, `album`) via `lofty`.
- `PalReader` for reading the trailing `PAL2` footer, deserializing the CBOR index, and seeking to individual track blobs.
- Typed error enum (`pal_core::error::Error`) powered by `thiserror`.
- Complete crate documentation, rustdoc comments, runnable in-memory doc-tests, and repository files (`README.md`, `FORMAT.md`, `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, `LICENSE`).
- Standard trait derives (`Clone`, `Copy`, `PartialEq`, `Eq` where supported) on `Footer`, `Metadata`, and `Track`.

### Changed

- Updated `Cargo.toml` license metadata to `GPL-3.0-only`.
- Updated `Metadata::remove_track` to remove matching track indices and decrement higher indices in playlists so playlist references stay aligned with `tracks`.
- Generalized `Metadata::push_playlist`'s `name` parameter to `impl Into<String>`.
- Switched `PalReader` fixed-buffer reads to `read_exact` and validated footer magic bytes via `Footer::from_bytes` to satisfy `clippy::unused_io_amount` and avoid silent partial reads or panics on invalid magic bytes.
- Removed an unused `lofty::config::ParseOptions` import in `src/lib.rs`.

### Fixed

- Added `#[serde(default)]` alongside `skip_serializing_if = "BTreeMap::is_empty"` on `Metadata::playlists` so archives without a `"playlists"` CBOR key (including empty-playlist archives written by `PalWriter`) deserialize without a missing-field error.
