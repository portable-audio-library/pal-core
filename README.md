# pal-core

`pal-core` is a Rust library crate for reading and writing `.pal` audio archive files.

A `.pal` file stores one or more raw audio tracks concatenated back-to-back, followed by a [CBOR](https://www.rfc-editor.org/rfc/rfc8949) metadata index and a fixed 24-byte `PAL2` footer. Putting the index and footer at the end of the file lets writers stream tracks directly without knowing total sizes upfront, while allowing readers to jump straight to the index and any track blob with constant seeks.

For the exact byte-level layout, see [FORMAT.md](FORMAT.md).

## Features

- Stream audio tracks into a single `.pal` archive with [`PalWriter`].
- Automatic tag extraction (`title`, `artist`, `album`) via [`lofty`](https://crates.io/crates/lofty) without parsing full audio stream properties.
- Random-access track reading with [`PalReader`], using the trailing 24-byte `PAL2` footer and CBOR index.
- Named playlists stored in the CBOR index as ordered lists of track indices (omitted when empty and defaulted on read for backwards compatibility).
- Extensible per-track metadata through an ordered `extra` map of arbitrary CBOR values.
- Generic over `std::io::Write` and `std::io::Read + std::io::Seek` — works with files, buffered streams, and in-memory cursors.

## Supported Audio Formats

Track blobs are stored verbatim as raw bytes, so `pal-core` preserves the original encoding. Tag probing in `PalWriter::add_track` uses `lofty` 0.26.0, which recognizes:

- AAC (ADTS)
- AIFF
- APE (Monkey's Audio)
- DFF (DSD Interchange File Format)
- DSF (DSD Stream File)
- FLAC
- MPEG-1/2 Audio (MP1, MP2, MP3)
- MP4 (M4A, M4B, etc.)
- Musepack (MPC)
- Ogg Vorbis
- Opus
- Speex
- WAV (Waveform Audio)
- WavPack

*(Custom resolvers registered with `lofty` are also supported.)*

## Quick Start

Add `pal-core` to your `Cargo.toml` (or use it as a path dependency in your workspace):

```toml
[dependencies]
pal-core = "0.1.0"
```

### Writing a `.pal` archive

```rust,no_run
use std::fs::File;
use pal_core::PalWriter;

fn main() -> pal_core::error::Result<()> {
    let out = File::create("playlist.pal")?;
    let mut writer = PalWriter::new("My Playlist", out);

    writer.metadata_mut().set_description(Some("Favorite tracks".to_string()));
    writer.add_track(File::open("track1.mp3")?)?;
    writer.add_track(File::open("track2.flac")?)?;
    writer.metadata_mut().push_playlist("Favorites", &[1, 0]);

    // Serializes the CBOR index and 24-byte PAL2 footer at the end of the file.
    writer.write()?;
    Ok(())
}
```

### Reading a `.pal` archive

```rust,no_run
use std::fs::File;
use pal_core::PalReader;

fn main() -> pal_core::error::Result<()> {
    let file = File::open("playlist.pal")?;
    let mut reader = PalReader::new(file)?;

    println!("Archive: {}", reader.metadata().name());
    println!("Format version: {}", reader.footer().version);

    if let Some(indices) = reader.metadata().playlist("Favorites") {
        println!("Favorites playlist track indices: {indices:?}");
    }

    let tracks = reader.metadata().tracks().to_vec();
    for track in &tracks {
        let mut buf = vec![0u8; track.length() as usize];
        reader.get_track_blob(track, &mut buf)?;
        println!(
            "Read '{}' ({} bytes at offset {})",
            track.title(),
            track.length(),
            track.index(),
        );
    }

    Ok(())
}
```

## PAL2 Footer Summary

Every `.pal` file ends with a fixed 24-byte footer using little-endian byte order:

| Offset | Size | Field | Description |
| ------ | ---- | ----- | ----------- |
| `0..8` | 8 | `index_offset` | `u64` LE byte offset where the CBOR index starts |
| `8..16` | 8 | `index_length` | `u64` LE byte length of the CBOR index |
| `16` | 1 | `version` | `u8` format version (currently `1`) |
| `17` | 1 | `flags` | `u8` flags byte (defaults to `0`) |
| `18..20` | 2 | *(reserved)* | Zero-filled bytes reserved for future use |
| `20..24` | 4 | `magic` | ASCII magic bytes `PAL2` (`50 41 4C 32`) |

See [FORMAT.md](FORMAT.md) for the complete binary specification and CBOR index schema.

## Development

```sh
cargo test
cargo clippy --all-targets
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```

Contributions are welcome — please read [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). Security issues should be reported as described in [SECURITY.md](SECURITY.md).

## License

`pal-core` is licensed under the **GNU General Public License v3.0 only** (`GPL-3.0-only`). See [LICENSE](LICENSE) for the full license text.
