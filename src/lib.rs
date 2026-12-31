//! Reading and writing `.pal` audio archive files (`PAL2` / version 1).
//!
//! A `.pal` file consists of three contiguous regions with no padding:
//!
//! 1. **Audio blob region** — raw input audio tracks concatenated verbatim
//!    starting at byte offset `0`.
//! 2. **CBOR metadata index** — a [`ciborium`]-encoded [`metadata::Metadata`]
//!    map describing the archive, each [`track::Track`]'s byte range
//!    (`[index, index + length)`), and optional named playlists mapping names
//!    to ordered track indices.
//! 3. **24-byte `PAL2` footer** — a little-endian [`footer::Footer`] storing
//!    `index_offset`, `index_length`, `version`, `flags`, 2 reserved bytes, and
//!    the `b"PAL2"` magic signature.
//!
//! Placing the index and footer at the end allows [`PalWriter`] to stream
//! audio blobs forward without knowing total archive size upfront, while
//! [`PalReader`] can locate the index and any track blob in constant seeks.
//! See `FORMAT.md` in the repository root for the complete byte-level
//! specification.
//!
//! # Round-trip example
//!
//! The example below builds a minimal valid WAV audio buffer in memory, writes
//! it to a `.pal` archive with [`PalWriter`], and reads it back verbatim with
//! [`PalReader`]:
//!
//! ```
//! use std::io::Cursor;
//! use pal_core::{PalReader, PalWriter, VERSION};
//!
//! // Minimal valid 48-byte PCM WAV (8 kHz, 8-bit mono, 4 silent samples).
//! let mut wav = Vec::with_capacity(48);
//! wav.extend_from_slice(b"RIFF");
//! wav.extend_from_slice(&40u32.to_le_bytes()); // file size - 8
//! wav.extend_from_slice(b"WAVEfmt ");
//! wav.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
//! wav.extend_from_slice(&1u16.to_le_bytes());  // audio format = PCM
//! wav.extend_from_slice(&1u16.to_le_bytes());  // channels = 1
//! wav.extend_from_slice(&8000u32.to_le_bytes()); // sample rate
//! wav.extend_from_slice(&8000u32.to_le_bytes()); // byte rate
//! wav.extend_from_slice(&1u16.to_le_bytes());  // block align
//! wav.extend_from_slice(&8u16.to_le_bytes());  // bits per sample
//! wav.extend_from_slice(b"data");
//! wav.extend_from_slice(&4u32.to_le_bytes());  // data chunk size
//! wav.extend_from_slice(&[0x80; 4]);           // 4 silent samples
//!
//! // Write the archive into an in-memory buffer.
//! let mut archive = Vec::new();
//! let mut writer = PalWriter::new("Demo Archive", Cursor::new(&mut archive));
//! writer.metadata_mut().set_description(Some("In-memory test".to_string()));
//! writer.add_track(Cursor::new(&wav))?;
//! writer.metadata_mut().push_playlist("Favorites", &[0]);
//! writer.write()?;
//!
//! // Read the archive back and verify footer, metadata, playlists, and raw track bytes.
//! let mut reader = PalReader::new(Cursor::new(&archive))?;
//! assert_eq!(reader.footer().version, VERSION);
//! assert_eq!(reader.metadata().name(), "Demo Archive");
//! assert_eq!(reader.metadata().description(), Some("In-memory test"));
//! assert_eq!(reader.metadata().playlist("Favorites"), Some(&[0][..]));
//!
//! let track = reader.metadata().tracks()[0].clone();
//! assert_eq!(track.title(), "No Name");
//! assert_eq!(track.length(), wav.len() as u64);
//!
//! let mut extracted = vec![0u8; track.length() as usize];
//! reader.get_track_blob(&track, &mut extracted)?;
//! assert_eq!(extracted, wav);
//! # Ok::<(), pal_core::error::Error>(())
//! ```

use std::{
    borrow::Cow,
    io::{Read, Seek, Write},
};

use lofty::{file::TaggedFileExt, tag::Accessor};

pub mod edit;
pub mod error;
pub mod footer;
pub mod metadata;
pub mod track;

/// Current `.pal` binary format version written into [`footer::Footer::version`].
pub const VERSION: u8 = 1;

/// Streaming writer that builds a `.pal` archive sequentially.
///
/// Tracks are appended directly to the underlying writer via
/// [`PalWriter::add_track`]. Call [`PalWriter::write`] once all tracks have
/// been added to append the CBOR metadata index and trailing 24-byte `PAL2`
/// footer.
pub struct PalWriter<W: Write> {
    metadata: metadata::Metadata,
    writer: W,
    footer: footer::Footer,

    blob_current_index: u64,
}

impl<W: Write> PalWriter<W> {
    /// Creates a new [`PalWriter`] with the given archive name and target writer.
    ///
    /// Initializes the footer version to [`VERSION`] and starts writing audio
    /// blobs at byte offset `0`.
    pub fn new(name: impl Into<String>, writer: W) -> Self {
        Self {
            metadata: metadata::Metadata::new(name),
            writer,
            footer: footer::Footer {
                version: VERSION,
                ..Default::default()
            },
            blob_current_index: 0,
        }
    }

    /// Returns a shared reference to the archive [`metadata::Metadata`].
    pub fn metadata(&self) -> &metadata::Metadata {
        &self.metadata
    }

    /// Returns a shared reference to the pending [`footer::Footer`].
    pub fn footer(&self) -> &footer::Footer {
        &self.footer
    }

    /// Returns a mutable reference to the archive [`metadata::Metadata`].
    pub fn metadata_mut(&mut self) -> &mut metadata::Metadata {
        &mut self.metadata
    }

    /// Returns a mutable reference to the pending [`footer::Footer`].
    pub fn footer_mut(&mut self) -> &mut footer::Footer {
        &mut self.footer
    }

    /// Returns the byte offset where the next audio blob (or CBOR index) will be written.
    pub fn blob_current_index(&self) -> u64 {
        self.blob_current_index
    }

    /// Overrides the byte offset tracked for the next appended blob or index.
    ///
    /// Useful when continuing an archive produced via [`PalReader::into_writer`].
    pub fn set_blob_current_index(&mut self, index: u64) {
        self.blob_current_index = index;
    }

    /// Probes audio tags with `lofty`, then copies the raw track stream into the archive.
    ///
    /// Only tags are parsed (`read_properties(false)`). The track's title
    /// defaults to `"No Name"` if no title tag is found, while `artist` and
    /// `album` are stored as `None` when absent. After probing, the input
    /// cursor is rewound to offset `0` so the full original stream is copied
    /// verbatim.
    ///
    /// # Errors
    ///
    /// Returns [`error::Error::FileParse`] if `lofty` cannot identify or parse
    /// the audio tags, or [`error::Error::Io`] if seeking or copying fails.
    pub fn add_track<T: Read + Seek>(&mut self, mut track: T) -> error::Result<()> {
        let tagged_file = lofty::probe::Probe::new(&mut track)
            .options(lofty::config::ParseOptions::new().read_properties(false))
            .guess_file_type()?
            .read()?;

        let tags = tagged_file
            .primary_tag()
            .or_else(|| tagged_file.first_tag());

        let name = tags
            .and_then(|t| t.title())
            .unwrap_or(std::borrow::Cow::Borrowed("No Name"));
        let artist = tags.and_then(|t| t.artist()).map(Cow::into_owned);
        let album = tags.and_then(|t| t.album()).map(Cow::into_owned);

        // lofty advances the cursor while probing headers/tags; rewind so the entire raw file is copied.
        track.rewind()?;
        let total_bytes_copied = std::io::copy(&mut track, &mut self.writer)?;

        self.metadata.push_track(
            track::Track::new(name)
                .with_index(self.blob_current_index)
                .with_length(total_bytes_copied)
                .with_artist(artist)
                .with_album(album),
        );
        self.blob_current_index += total_bytes_copied;

        Ok(())
    }

    /// Copies a raw track stream into the archive using caller-supplied [`track::Track`] metadata.
    ///
    /// Unlike [`PalWriter::add_track`], this method skips `lofty` tag probing
    /// and does not require `Seek`. The metadata's `index` and `length` are
    /// overwritten with the current blob offset and number of bytes copied.
    ///
    /// # Errors
    ///
    /// Returns [`error::Error::Io`] if reading from `track` or writing to the
    /// archive fails.
    pub fn add_track_raw<T: Read>(
        &mut self,
        mut track: T,
        track_metadata: track::Track,
    ) -> error::Result<()> {
        let total_bytes_copied = std::io::copy(&mut track, &mut self.writer)?;

        self.metadata.push_track(
            track_metadata
                .with_index(self.blob_current_index)
                .with_length(total_bytes_copied),
        );
        self.blob_current_index += total_bytes_copied;

        Ok(())
    }

    /// Finalizes the archive by appending the CBOR metadata index and 24-byte `PAL2` footer.
    ///
    /// # Errors
    ///
    /// Returns [`error::Error::CiboriumSerError`] if metadata serialization
    /// fails, or [`error::Error::Io`] if writing the index or footer fails.
    pub fn write(mut self) -> error::Result<()> {
        let mut metadata_buf = vec![];
        ciborium::into_writer(&self.metadata, &mut metadata_buf)?;

        // Record the exact index span immediately after the last copied audio blob.
        self.footer.index_offset = self.blob_current_index;
        self.footer.index_length = metadata_buf.len() as u64;

        self.writer.write_all(&metadata_buf)?;

        self.writer.write_all(&self.footer.to_bytes())?;

        Ok(())
    }
}

/// Random-access reader for `.pal` archives.
///
/// Opening a reader seeks to the final 24 bytes of the stream to parse the
/// [`footer::Footer`], then seeks to [`footer::Footer::index_offset`] to decode
/// the CBOR [`metadata::Metadata`] index. Individual track blobs are read on
/// demand via [`PalReader::get_track_blob`].
pub struct PalReader<R: Read + Seek> {
    reader: R,
    metadata: metadata::Metadata,
    footer: footer::Footer,
}

impl<R: Read + Seek> PalReader<R> {
    /// Opens a `.pal` archive by reading its trailing `PAL2` footer and CBOR index.
    ///
    /// # Errors
    ///
    /// Returns [`error::Error::InvalidMagic`] if the footer does not end with
    /// `b"PAL2"`, [`error::Error::CiboriumDeError`] if the CBOR index cannot be
    /// decoded, or [`error::Error::Io`] if seeking or reading fails.
    pub fn new(mut reader: R) -> error::Result<Self> {
        let mut footer_buf = [0u8; footer::FOOTER_SIZE];

        // Footer occupies the final 24 bytes of the archive.
        reader.seek(std::io::SeekFrom::End(-(footer::FOOTER_SIZE as i64)))?;
        reader.read_exact(&mut footer_buf)?;

        let footer = footer::Footer::from_bytes(footer_buf)?;

        let mut metadata_buf = vec![0u8; footer.index_length as usize];

        reader.seek(std::io::SeekFrom::Start(footer.index_offset))?;
        reader.read_exact(&mut metadata_buf)?;

        let metadata: metadata::Metadata = ciborium::from_reader(&metadata_buf[..])?;

        Ok(Self {
            reader,
            footer,
            metadata,
        })
    }

    /// Returns a shared reference to the decoded [`metadata::Metadata`] index.
    pub fn metadata(&self) -> &metadata::Metadata {
        &self.metadata
    }

    /// Returns a shared reference to the decoded [`footer::Footer`].
    pub fn footer(&self) -> &footer::Footer {
        &self.footer
    }

    /// Returns a mutable reference to the decoded [`metadata::Metadata`] index.
    pub fn metadata_mut(&mut self) -> &mut metadata::Metadata {
        &mut self.metadata
    }

    /// Returns a mutable reference to the decoded [`footer::Footer`].
    pub fn footer_mut(&mut self) -> &mut footer::Footer {
        &mut self.footer
    }

    /// Reads bytes for `track` into `buf`, starting at [`track::Track::index`].
    ///
    /// Callers should size `buf` to `track.length() as usize` to read the full
    /// track blob exactly.
    ///
    /// # Errors
    ///
    /// Returns [`error::Error::Io`] if seeking fails or if fewer than
    /// `buf.len()` bytes remain in the stream.
    pub fn get_track_blob(&mut self, track: &track::Track, buf: &mut [u8]) -> error::Result<()> {
        // Seek directly to the track's recorded start offset and fill the caller's bounded slice.
        self.reader.seek(std::io::SeekFrom::Start(track.index()))?;
        self.reader.read_exact(buf)?;

        Ok(())
    }

    /// Converts this reader into a [`PalWriter`] targeting `writer`, preserving
    /// the loaded [`metadata::Metadata`] and [`footer::Footer`].
    ///
    /// `blob_current_index` is initialized to `0`; call
    /// [`PalWriter::set_blob_current_index`] before appending if existing blobs
    /// are already present in `writer`.
    pub fn into_writer<W: Write>(self, writer: W) -> PalWriter<W> {
        PalWriter {
            metadata: self.metadata,
            writer,
            footer: self.footer,
            blob_current_index: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, SeekFrom};

    use super::*;

    fn minimal_wav(samples: &[u8]) -> Vec<u8> {
        let data_len = samples.len() as u32;
        let riff_len = 36 + data_len;
        let mut wav = Vec::with_capacity(44 + samples.len());
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&riff_len.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&8000u32.to_le_bytes()); // sample rate
        wav.extend_from_slice(&8000u32.to_le_bytes()); // byte rate
        wav.extend_from_slice(&1u16.to_le_bytes()); // block align
        wav.extend_from_slice(&8u16.to_le_bytes()); // bits per sample
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        wav.extend_from_slice(samples);
        wav
    }

    fn minimal_wav_with_info_tags(
        samples: &[u8],
        title: &str,
        artist: &str,
        album: &str,
    ) -> Vec<u8> {
        fn push_subchunk(buf: &mut Vec<u8>, id: &[u8; 4], text: &str) {
            let mut value = text.as_bytes().to_vec();
            value.push(0); // null-terminated C string per RIFF INFO spec
            buf.extend_from_slice(id);
            buf.extend_from_slice(&(value.len() as u32).to_le_bytes());
            buf.extend_from_slice(&value);
            if value.len() % 2 == 1 {
                buf.push(0); // word alignment pad byte
            }
        }

        let mut list_body = Vec::new();
        list_body.extend_from_slice(b"INFO");
        push_subchunk(&mut list_body, b"INAM", title);
        push_subchunk(&mut list_body, b"IART", artist);
        push_subchunk(&mut list_body, b"IPRD", album);

        let mut wav = minimal_wav(samples);
        wav.extend_from_slice(b"LIST");
        wav.extend_from_slice(&(list_body.len() as u32).to_le_bytes());
        wav.extend_from_slice(&list_body);

        let riff_len = (wav.len() - 8) as u32;
        wav[4..8].copy_from_slice(&riff_len.to_le_bytes());
        wav
    }

    #[test]
    fn empty_archive_roundtrip() {
        let mut archive = Vec::new();
        let writer = PalWriter::new("Empty", Cursor::new(&mut archive));
        assert_eq!(writer.blob_current_index(), 0);
        writer.write().unwrap();

        let reader = PalReader::new(Cursor::new(&archive)).unwrap();
        assert_eq!(reader.footer().version, VERSION);
        assert_eq!(reader.footer().flags, 0);
        assert_eq!(reader.footer().index_offset, 0);
        assert_eq!(
            reader.footer().index_offset
                + reader.footer().index_length
                + footer::FOOTER_SIZE as u64,
            archive.len() as u64
        );
        assert_eq!(reader.metadata().name(), "Empty");
        assert!(reader.metadata().tracks().is_empty());
        assert!(reader.metadata().playlists().is_empty());
    }

    #[test]
    fn multiple_tracks_roundtrip_and_random_access() {
        let wav_a = minimal_wav(&[0x10; 4]);
        let wav_b = minimal_wav(&[0x20; 12]);
        let wav_c = minimal_wav(&[0x30; 8]);
        let inputs = [&wav_a, &wav_b, &wav_c];

        let mut archive = Vec::new();
        let mut writer = PalWriter::new("Multi", Cursor::new(&mut archive));
        let mut expected_offset = 0u64;
        for wav in inputs {
            writer.add_track(Cursor::new(wav)).unwrap();
            expected_offset += wav.len() as u64;
            assert_eq!(writer.blob_current_index(), expected_offset);
        }
        writer.write().unwrap();

        let mut reader = PalReader::new(Cursor::new(&archive)).unwrap();
        assert_eq!(reader.footer().index_offset, expected_offset);
        assert_eq!(
            reader.footer().index_offset
                + reader.footer().index_length
                + footer::FOOTER_SIZE as u64,
            archive.len() as u64
        );

        let tracks = reader.metadata().tracks().to_vec();
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0].index(), 0);
        assert_eq!(tracks[1].index(), wav_a.len() as u64);
        assert_eq!(tracks[2].index(), (wav_a.len() + wav_b.len()) as u64);

        // Read tracks out of order to verify random-access seeking.
        for idx in [2, 0, 1] {
            let track = &tracks[idx];
            assert_eq!(track.title(), "No Name");
            assert_eq!(track.artist(), None);
            assert_eq!(track.album(), None);
            assert_eq!(track.length(), inputs[idx].len() as u64);

            let mut buf = vec![0u8; track.length() as usize];
            reader.get_track_blob(track, &mut buf).unwrap();
            assert_eq!(&buf, inputs[idx]);
        }
    }

    #[test]
    fn add_track_extracts_riff_info_tags_and_preserves_blob() {
        let wav = minimal_wav_with_info_tags(&[0x80; 6], "Test Song", "Test Artist", "Test Album");

        let mut archive = Vec::new();
        let mut writer = PalWriter::new("Tagged", Cursor::new(&mut archive));
        writer.add_track(Cursor::new(&wav)).unwrap();
        writer.write().unwrap();

        let mut reader = PalReader::new(Cursor::new(&archive)).unwrap();
        let track = reader.metadata().tracks()[0].clone();
        assert_eq!(track.title(), "Test Song");
        assert_eq!(track.artist(), Some("Test Artist"));
        assert_eq!(track.album(), Some("Test Album"));

        let mut extracted = vec![0u8; track.length() as usize];
        reader.get_track_blob(&track, &mut extracted).unwrap();
        assert_eq!(extracted, wav);
    }

    #[test]
    fn add_track_non_zero_cursor_errors_without_rewinding_before_probe() {
        let wav = minimal_wav(&[0x55; 10]);
        let mut cursor = Cursor::new(&wav);
        cursor.seek(SeekFrom::Start(16)).unwrap();

        let mut archive = Vec::new();
        let mut writer = PalWriter::new("MidCursor", Cursor::new(&mut archive));
        let err = writer.add_track(cursor).unwrap_err();
        assert!(matches!(err, error::Error::FileParse(_)));
        assert!(writer.metadata().tracks().is_empty());
        assert_eq!(writer.blob_current_index(), 0);
    }

    #[test]
    fn add_track_invalid_data_errors_without_mutating_state() {
        let mut archive = Vec::new();
        let mut writer = PalWriter::new("Invalid", Cursor::new(&mut archive));
        let err = writer
            .add_track(Cursor::new(b"not an audio file"))
            .unwrap_err();
        assert!(matches!(err, error::Error::FileParse(_)));
        assert!(writer.metadata().tracks().is_empty());
        assert_eq!(writer.blob_current_index(), 0);
    }

    #[test]
    fn reader_error_cases() {
        // Shorter than FOOTER_SIZE.
        let err = PalReader::new(Cursor::new(vec![0u8; footer::FOOTER_SIZE - 1]));
        assert!(matches!(err, Err(error::Error::Io(_))));

        // Valid archive fixture for corruption tests.
        let wav = minimal_wav(&[0x80; 4]);
        let mut valid_archive = Vec::new();
        let mut writer = PalWriter::new("Valid", Cursor::new(&mut valid_archive));
        writer.add_track(Cursor::new(&wav)).unwrap();
        writer.write().unwrap();

        // Corrupt magic bytes.
        let mut bad_magic = valid_archive.clone();
        *bad_magic.last_mut().unwrap() = b'X';
        assert!(matches!(
            PalReader::new(Cursor::new(&bad_magic)),
            Err(error::Error::InvalidMagic)
        ));

        // Corrupt CBOR index payload while keeping the footer valid.
        let mut bad_cbor = valid_archive.clone();
        let index_start = wav.len();
        bad_cbor[index_start] = 0xFF;
        assert!(matches!(
            PalReader::new(Cursor::new(&bad_cbor)),
            Err(error::Error::CiboriumDeError(_))
        ));

        // Footer pointing past EOF.
        let mut bad_offset = Vec::new();
        let footer = footer::Footer {
            index_offset: 10_000,
            index_length: 16,
            version: VERSION,
            flags: 0,
        };
        bad_offset.extend_from_slice(&footer.to_bytes());
        assert!(matches!(
            PalReader::new(Cursor::new(&bad_offset)),
            Err(error::Error::Io(_))
        ));
    }

    #[test]
    fn get_track_blob_errors_when_buffer_exceeds_stream() {
        let wav = minimal_wav(&[0x42; 4]);
        let mut archive = Vec::new();
        let mut writer = PalWriter::new("ShortRead", Cursor::new(&mut archive));
        writer.add_track(Cursor::new(&wav)).unwrap();
        writer.write().unwrap();

        let mut reader = PalReader::new(Cursor::new(&archive)).unwrap();
        let track = reader.metadata().tracks()[0].clone();
        let mut oversized = vec![0u8; archive.len() + 1];
        assert!(matches!(
            reader.get_track_blob(&track, &mut oversized),
            Err(error::Error::Io(_))
        ));
    }

    #[test]
    fn into_writer_preserves_metadata_and_appends_track() {
        let wav_one = minimal_wav(&[0x11; 4]);
        let wav_two = minimal_wav(&[0x22; 8]);

        let mut first_archive = Vec::new();
        let mut writer = PalWriter::new("Growing", Cursor::new(&mut first_archive));
        writer.add_track(Cursor::new(&wav_one)).unwrap();
        writer.write().unwrap();

        let reader = PalReader::new(Cursor::new(&first_archive)).unwrap();
        let existing_blob_end = reader.footer().index_offset;
        let existing_blobs = first_archive[..existing_blob_end as usize].to_vec();

        let mut second_archive = existing_blobs;
        let cursor_pos = second_archive.len() as u64;
        let mut cursor = Cursor::new(&mut second_archive);
        cursor.seek(SeekFrom::Start(cursor_pos)).unwrap();

        let mut resumed = reader.into_writer(cursor);
        assert_eq!(resumed.blob_current_index(), 0);
        resumed.set_blob_current_index(existing_blob_end);
        resumed
            .metadata_mut()
            .set_description("Extended".to_string());
        resumed.add_track(Cursor::new(&wav_two)).unwrap();
        resumed.metadata_mut().push_playlist("Reverse", &[1, 0]);
        resumed.write().unwrap();

        let mut reader = PalReader::new(Cursor::new(&second_archive)).unwrap();
        assert_eq!(reader.metadata().name(), "Growing");
        assert_eq!(reader.metadata().description(), Some("Extended"));
        assert_eq!(reader.metadata().tracks().len(), 2);
        assert_eq!(reader.metadata().playlist("Reverse"), Some(&[1, 0][..]));

        let tracks = reader.metadata().tracks().to_vec();
        let mut buf_one = vec![0u8; tracks[0].length() as usize];
        let mut buf_two = vec![0u8; tracks[1].length() as usize];
        reader.get_track_blob(&tracks[0], &mut buf_one).unwrap();
        reader.get_track_blob(&tracks[1], &mut buf_two).unwrap();
        assert_eq!(buf_one, wav_one);
        assert_eq!(buf_two, wav_two);
    }

    #[test]
    fn writer_and_reader_metadata_and_footer_accessors() {
        let mut archive = Vec::new();
        let mut writer = PalWriter::new("Accessors", Cursor::new(&mut archive));
        assert_eq!(writer.metadata().name(), "Accessors");
        assert_eq!(writer.footer().version, VERSION);
        writer.footer_mut().flags = 0x07;
        writer.metadata_mut().set_description("Desc".to_string());
        writer.write().unwrap();

        let mut reader = PalReader::new(Cursor::new(&archive)).unwrap();
        assert_eq!(reader.footer().flags, 0x07);
        assert_eq!(reader.metadata().description(), Some("Desc"));

        reader.footer_mut().flags = 0x09;
        reader.metadata_mut().set_name("Modified");
        assert_eq!(reader.footer().flags, 0x09);
        assert_eq!(reader.metadata().name(), "Modified");
    }
}
