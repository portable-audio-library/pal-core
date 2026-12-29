# Security Policy

## Supported Versions

| Version | Supported |
| ------- | --------- |
| `0.1.x` | Yes |

## Reporting a Vulnerability

Please **do not** open a public issue for suspected security vulnerabilities.

Instead, report vulnerabilities privately to the repository maintainers using the hosting platform's private security advisory / vulnerability reporting channel, or contact the maintainer directly. Include:

- A clear description of the issue and its impact.
- Affected crate version (`pal-core` version and Rust toolchain version).
- Steps to reproduce or a minimal proof-of-concept input (if available).

We will acknowledge reports as soon as possible and coordinate a fix before public disclosure.

## Security Considerations for Untrusted `.pal` Files

`pal-core` parses binary offsets and structured CBOR directly from the input stream. When processing untrusted or user-supplied `.pal` files, callers should be aware of the following areas:

- **Unbounded allocations from footer/track lengths:** `Footer::index_length` and `Track::length` are 64-bit unsigned integers read from the file. Passing an untrusted file with a very large `index_length` directly to `PalReader::new` (or allocating `vec![0u8; track.length() as usize]` without bounds checks) can trigger excessive memory allocation or an out-of-memory abort.
- **Integer overflow and out-of-bounds offsets:** Validate that `index_offset.checked_add(index_length)` and `track.index().checked_add(track.length())` do not overflow and fit within the actual file length (and for tracks, within `footer.index_offset`).
- **Out-of-bounds playlist indices:** Playlist entries are arbitrary unsigned integers read from the CBOR `"playlists"` map. Always bounds-check playlist indices against `metadata.tracks().len()` (for example with `tracks().get(index)` or `Metadata::playlist_tracks`) rather than indexing `tracks()` directly, which can panic on malformed input.
- **32-bit truncation:** Casting `u64` offsets or lengths to `usize` can truncate on 32-bit platforms; use `usize::try_from` when checking sizes. Similarly, CBOR playlist indices deserialized into `usize` fail if a value exceeds `usize::MAX` on the target architecture.
- **Malformed CBOR input:** Deeply nested or malformed CBOR payloads in the index region may cause deserialization errors or high CPU/memory usage inside `ciborium`.
- **Untrusted audio payloads:** `PalWriter::add_track` invokes `lofty` to probe tags from input streams. Keep `lofty` and `ciborium` updated when security fixes are released.
- **Panic on `From<[u8; 24]>`:** Converting raw bytes with `Footer::from(bytes)` panics on invalid magic bytes; always prefer `Footer::from_bytes(bytes)` for untrusted input.
