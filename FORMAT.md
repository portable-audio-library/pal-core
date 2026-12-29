# `.pal` Binary Format Specification (PAL2 / Version 1)

This document describes the exact byte-level layout of `.pal` files produced and consumed by `pal-core` `0.1.0` (`VERSION = 1`, footer magic `PAL2`).

## 1. High-Level File Layout

A `.pal` file consists of three contiguous regions with no padding or alignment gaps between them:

```text
+--------------------------------------+  offset = 0
|          Audio Blob Region           |
|  (raw track bytes concatenated       |
|   back-to-back, verbatim)            |
+--------------------------------------+  offset = footer.index_offset
|         CBOR Metadata Index          |
|  (RFC 8949 encoded Metadata map)     |
+--------------------------------------+  offset = footer.index_offset + footer.index_length
|       PAL2 Footer (24 bytes)         |
|  (little-endian integers + "PAL2")   |
+--------------------------------------+  offset = file_size
```

For files written sequentially by `PalWriter`:

```text
footer.index_offset + footer.index_length + 24 == file_size
```

Because the index and footer are appended at the end of the file, writers can stream audio blobs in a single forward pass without buffering the entire archive in memory or seeking backwards.

## 2. Endianness & Primitive Rules

- All multi-byte integers in the 24-byte `PAL2` footer are **unsigned little-endian** (`u64::to_le_bytes` / `u64::from_le_bytes`).
- All integers and structures inside the CBOR index follow standard **RFC 8949 (CBOR)** encoding rules as implemented by `ciborium`.
- All strings inside the CBOR index are valid UTF-8 text strings (CBOR major type 3).
- Magic bytes are raw ASCII bytes with no null terminator.

## 3. Audio Blob Region

- Starts at byte offset `0`.
- Contains the exact, unmodified bytes of each input audio file concatenated sequentially.
- No per-track header, frame wrapper, compression, or padding is added by `pal-core`.
- Each track's exact byte range is recorded in the CBOR index via its `index` (starting byte offset from byte `0` of the `.pal` file) and `length` (exact byte count).
- For any track entry, the slice `[track.index, track.index + track.length)` MUST lie within `[0, footer.index_offset)`.

## 4. CBOR Metadata Index Schema

The index region starts at `footer.index_offset` and spans exactly `footer.index_length` bytes. It contains a single CBOR map representing the `Metadata` struct.

### 4.1 `Metadata` Map

| Key | CBOR Type | Rust Type | Presence | Description |
| --- | --------- | --------- | -------- | ----------- |
| `"name"` | text string | `String` | Always serialized | Archive / playlist display name. |
| `"description"` | text string or `null` | `Option<String>` | Always serialized | Optional archive description (`null` when absent). |
| `"tracks"` | array of maps | `Vec<Track>` | Always serialized | Ordered list of track index entries. |
| `"playlists"` | map (`string -> array of unsigned ints`) | `BTreeMap<String, Vec<usize>>` | Omitted when empty; defaults to empty on read | Sorted map of named playlists referencing ordered 0-based indices into `"tracks"` (`#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]`). |

> **Note:** `Metadata::description` does **not** use `#[serde(skip_serializing_if = "Option::is_none")]`, so `PalWriter` always emits the `"description"` key (with CBOR `null` if `None`). Readers deserializing via `serde` accept either `null` or a missing key as `None`. Conversely, `Metadata::playlists` is omitted from the serialized CBOR map when empty and defaults to an empty `BTreeMap` if absent on read, preserving backwards compatibility with archives created without playlists.
>
> **Playlist Track Indices:** Each unsigned integer in a playlist array is a 0-based index into `"tracks"`. Valid indices satisfy `index < tracks.len()`. Playlists may reference the same track multiple times or be empty (if present with an empty array, `"playlists"` itself is non-empty and will be serialized). Because `Metadata::playlists` uses a `BTreeMap`, playlist names are serialized in sorted UTF-8 order.

### 4.2 `Track` Map

Each element of `"tracks"` is a CBOR map representing a `Track` struct:

| Key | CBOR Type | Rust Type | Presence | Description |
| --- | --------- | --------- | -------- | ----------- |
| `"index"` | unsigned int | `u64` | Always serialized | Starting byte offset of the track blob relative to byte `0` of the file. |
| `"length"` | unsigned int | `u64` | Always serialized | Byte length of the track blob. |
| `"title"` | text string | `String` | Always serialized | Track title. `PalWriter::add_track` falls back to `"No Name"` when no title tag is found. |
| `"artist"` | text string | `Option<String>` | Omitted when `None` | Optional artist name (`#[serde(skip_serializing_if = "Option::is_none")]`). |
| `"album"` | text string | `Option<String>` | Omitted when `None` | Optional album name (`#[serde(skip_serializing_if = "Option::is_none")]`). |
| `"extra"` | map (`string -> any`) | `BTreeMap<String, ciborium::Value>` | Always serialized | Sorted map of extension key/value pairs (`{}` when empty). Values may be any valid CBOR item. |

### 4.3 Example Decoded Index (CBOR Diagnostic Notation)

```text
{
  "name": "My Playlist",
  "description": null,
  "tracks": [
    {
      "index": 0,
      "length": 4123456,
      "title": "Track One",
      "artist": "Example Artist",
      "album": "Example Album",
      "extra": {}
    },
    {
      "index": 4123456,
      "length": 3100200,
      "title": "No Name",
      "extra": {}
    }
  ],
  "playlists": {
    "Favorites": [1, 0]
  }
}
```

When no playlists are defined, the `"playlists"` key is omitted entirely.

### 4.4 Schema Stability Rules

- Existing field names, key spellings, and CBOR types MUST NOT be changed under `VERSION = 1`.
- Optional/omitted key behavior (`artist` and `album` omitted when `None`; `description` serialized as `null` when `None`; `extra` always serialized as a map; `playlists` omitted when empty and defaulted on read) is part of the v1 wire format.
- Forward-compatible custom metadata SHOULD be placed in a track's `"extra"` map rather than altering top-level fields.

## 5. PAL2 Footer (24 Bytes)

The footer occupies the final 24 bytes of the file (`[file_size - 24, file_size)`):

```text
Byte Offset:  0         8        16  17  18    20      24
              +---------+---------+---+---+----+-------+
Field:        | index_  | index_  | v | f | rs | "PAL2"|
              | offset  | length  | e | l | vd | magic |
              | (u64LE) | (u64LE) | r | g |    |       |
              +---------+---------+---+---+----+-------+
```

| Offset | Size (bytes) | Field | Encoding | Value / Meaning |
| ------ | ------------ | ----- | -------- | --------------- |
| `0..8` | 8 | `index_offset` | `u64` LE | Byte offset from start of file to the CBOR metadata index. |
| `8..16` | 8 | `index_length` | `u64` LE | Exact byte length of the CBOR metadata index. |
| `16` | 1 | `version` | `u8` | Format version number. Currently `1` (`pal_core::VERSION`). |
| `17` | 1 | `flags` | `u8` | Bitfield reserved for future flags. Currently `0`. |
| `18..20` | 2 | *(reserved)* | raw bytes | Zeroed (`0x00, 0x00`) on write; ignored on read. |
| `20..24` | 4 | `magic` | ASCII | Fixed signature `b"PAL2"` (`[0x50, 0x41, 0x4C, 0x32]`). |

> Bytes `17..20` comprise 3 bytes between `version` (byte `16`) and the `PAL2` magic bytes (bytes `20..24`): 1 `flags` byte followed by 2 reserved bytes.

### Reading Algorithm

1. Seek to `SeekFrom::End(-24)`.
2. Read exactly 24 bytes into a buffer.
3. Verify bytes `20..24` equal `b"PAL2"`; otherwise reject with `Error::InvalidMagic`.
4. Decode `index_offset` (`0..8`, `u64` LE), `index_length` (`8..16`, `u64` LE), `version` (`16`), and `flags` (`17`).
5. Seek to `SeekFrom::Start(index_offset)`.
6. Read exactly `index_length` bytes and decode the CBOR `Metadata` map.
7. To read a track blob, seek to `SeekFrom::Start(track.index)` and read `track.length` bytes.

## 6. Compatibility & Operational Notes

- **MP3 Frame Concatenation:** Because MPEG audio streams are frame-based, raw concatenation of MP3 blobs can often be scanned sequentially by tolerant decoders. However, any embedded ID3v2/ID3v1 tags or Xing/VBRI headers from the original input files remain intact inside each track's blob, so naive sequential playback may encounter mid-stream metadata headers or inaccurate total duration estimates.
- **Container Formats (FLAC, MP4/M4A, Ogg, WAV, etc.):** Non-concatenable container formats MUST be accessed per-track using `[track.index, track.index + track.length)` rather than fed as a single combined stream.
- **Mixed Formats:** A single `.pal` archive may contain tracks of different audio formats, since blobs are stored independently and verbatim. `pal-core` does not store a format identifier in v1 by default (callers may store one in `track.extra`).
- **Untrusted Input Safety:** `index_length` and `track.length` are `u64` values stored in the file. Applications accepting untrusted `.pal` files should validate `index_offset`, `index_length`, `track.index`, and `track.length` against the actual file size using checked arithmetic before allocating buffers, and should bounds-check playlist indices against `tracks.len()` (e.g., via `tracks.get(idx)` or `Metadata::playlist_tracks`). See [SECURITY.md](SECURITY.md) for details.
