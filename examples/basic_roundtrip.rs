//! Self-contained in-memory round-trip example.
//!
//! Run with:
//!
//! ```sh
//! cargo run --example basic_roundtrip
//! ```

use std::io::Cursor;

use ciborium::Value;
use pal_core::{PalReader, PalWriter, error::Result};

fn minimal_wav(samples: &[u8]) -> Vec<u8> {
    let data_len = samples.len() as u32;
    let riff_len = 36 + data_len;
    let mut wav = Vec::with_capacity(44 + samples.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_len.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(samples);
    wav
}

fn main() -> Result<()> {
    let track_one = minimal_wav(&[0x80; 8]);
    let track_two = minimal_wav(&[0x70; 16]);
    let inputs = [&track_one, &track_two];

    // Build a .pal archive in memory.
    let mut archive = Vec::new();
    let mut writer = PalWriter::new("Example Archive", Cursor::new(&mut archive));
    writer
        .metadata_mut()
        .set_description("Created purely in memory".to_string());

    for wav in inputs {
        writer.add_track(Cursor::new(wav))?;
    }

    // Attach custom extension metadata and a named playlist.
    let mut tracks = writer.metadata().tracks().to_vec();
    tracks[0].set_title("Opening Tone");
    tracks[0].insert_extra("extension", Value::Text("wav".to_string()));
    tracks[1].set_title("Second Tone");
    tracks[1].insert_extra("extension", Value::Text("wav".to_string()));
    writer.metadata_mut().set_tracks(tracks);
    writer.metadata_mut().push_playlist("Favorites", &[1, 0]);

    writer.write()?;
    println!("Wrote {} bytes into in-memory .pal archive", archive.len());

    // Open the archive back and verify every track blob verbatim.
    let mut reader = PalReader::new(Cursor::new(&archive))?;
    println!("{:#?}", reader.metadata());
    println!("{:#?}", reader.footer());

    let tracks = reader.metadata().tracks().to_vec();
    for (i, track) in tracks.iter().enumerate() {
        let mut buf = vec![0u8; track.length() as usize];
        reader.get_track_blob(track, &mut buf)?;
        assert_eq!(&buf, inputs[i]);
        println!(
            "Verified track #{i} '{}' ({} bytes at offset {})",
            track.title(),
            track.length(),
            track.index()
        );
    }

    Ok(())
}
