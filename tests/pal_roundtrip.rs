use std::{
    fs::{self, File},
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use ciborium::Value;
use pal_core::{
    PalReader, PalWriter, VERSION,
    error::Error,
    footer::{FOOTER_SIZE, Footer},
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "pal_core_{label}_{}_{}_{}",
            std::process::id(),
            nanos,
            seq
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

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

fn minimal_wav_with_info_tags(samples: &[u8], title: &str, artist: &str, album: &str) -> Vec<u8> {
    fn push_subchunk(buf: &mut Vec<u8>, id: &[u8; 4], text: &str) {
        let mut value = text.as_bytes().to_vec();
        value.push(0);
        buf.extend_from_slice(id);
        buf.extend_from_slice(&(value.len() as u32).to_le_bytes());
        buf.extend_from_slice(&value);
        if value.len() % 2 == 1 {
            buf.push(0);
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
fn pack_and_extract_directory_roundtrip() {
    let temp = TempDir::new("dir_roundtrip");
    let input_dir = temp.path().join("in");
    let out_dir = temp.path().join("out");
    let archive_path = temp.path().join("test.pal");
    fs::create_dir_all(&input_dir).unwrap();
    fs::create_dir_all(&out_dir).unwrap();

    let tagged = minimal_wav_with_info_tags(&[0x10; 16], "Alpha", "Composer", "Suite");
    let untagged = minimal_wav(&[0x20; 24]);

    fs::write(input_dir.join("01_alpha.wav"), &tagged).unwrap();
    fs::write(input_dir.join("02_untagged.wav"), &untagged).unwrap();
    // Non-audio file should be ignored by directory packing.
    fs::write(input_dir.join("notes.txt"), b"ignore me").unwrap();

    // Pack directory into a .pal archive (mirrors src/main.rs workflow).
    let mut entries: Vec<_> = fs::read_dir(&input_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("wav"))
        .collect();
    entries.sort();

    let mut writer = PalWriter::new("Test", File::create(&archive_path).unwrap());
    writer
        .metadata_mut()
        .set_description("Directory roundtrip".to_string());
    for path in &entries {
        let file = File::open(path).unwrap();
        writer.add_track(file).unwrap();
    }
    writer.metadata_mut().push_playlist("Reversed", &[1, 0]);
    writer.write().unwrap();

    // Read archive back and extract tracks to out_dir.
    let file_len = fs::metadata(&archive_path).unwrap().len();
    let mut reader = PalReader::new(File::open(&archive_path).unwrap()).unwrap();
    assert_eq!(reader.footer().version, VERSION);
    assert_eq!(reader.metadata().name(), "Test");
    assert_eq!(reader.metadata().description(), Some("Directory roundtrip"));
    assert_eq!(
        reader.footer().index_offset + reader.footer().index_length + FOOTER_SIZE as u64,
        file_len
    );

    let tracks = reader.metadata().tracks().to_vec();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0].title(), "Alpha");
    assert_eq!(tracks[0].artist(), Some("Composer"));
    assert_eq!(tracks[0].album(), Some("Suite"));
    assert_eq!(tracks[1].title(), "No Name");

    let expected = [&tagged, &untagged];
    for (i, track) in tracks.iter().enumerate() {
        let mut buf = vec![0u8; track.length() as usize];
        reader.get_track_blob(track, &mut buf).unwrap();

        let out_file_path = out_dir.join(format!("{}.wav", track.title()));
        let mut out_file = File::create(&out_file_path).unwrap();
        out_file.write_all(&buf).unwrap();

        assert_eq!(&fs::read(&out_file_path).unwrap(), expected[i]);
    }
}

#[test]
fn playlists_and_extra_metadata_roundtrip() {
    let wav_a = minimal_wav(&[0x01; 6]);
    let wav_b = minimal_wav(&[0x02; 10]);

    let mut archive = Vec::new();
    let mut writer = PalWriter::new("Curated", Cursor::new(&mut archive));
    writer.add_track(Cursor::new(&wav_a)).unwrap();
    writer.add_track(Cursor::new(&wav_b)).unwrap();

    let mut tracks = writer.metadata().tracks().to_vec();
    tracks[0].insert_extra("ext", Value::Text("wav".to_string()));
    tracks[0].insert_extra("bpm", Value::Integer(120.into()));
    tracks[1].insert_extra("ext", Value::Text("wav".to_string()));
    writer.metadata_mut().set_tracks(tracks);

    writer.metadata_mut().push_playlist("Loop", &[1, 0, 1]);
    writer.metadata_mut().push_to_playlist("Single", 0);
    writer.write().unwrap();

    let reader = PalReader::new(Cursor::new(&archive)).unwrap();
    let loop_titles: Vec<&str> = reader
        .metadata()
        .playlist_tracks("Loop")
        .unwrap()
        .iter()
        .map(|t| t.title())
        .collect();
    assert_eq!(loop_titles, vec!["No Name", "No Name", "No Name"]);
    assert_eq!(reader.metadata().playlist("Loop"), Some(&[1, 0, 1][..]));
    assert_eq!(
        reader.metadata().tracks()[0].extra("bpm"),
        Some(&Value::Integer(120.into()))
    );
    assert_eq!(
        reader.metadata().tracks()[1].extra("ext"),
        Some(&Value::Text("wav".to_string()))
    );
}

#[test]
fn public_error_variants_on_invalid_inputs() {
    let mut buf = Vec::new();
    let mut writer = PalWriter::new("Errors", Cursor::new(&mut buf));
    assert!(matches!(
        writer.add_track(Cursor::new(b"garbage")),
        Err(Error::FileParse(_))
    ));

    let mut short = vec![0u8; 4];
    assert!(matches!(
        PalReader::new(Cursor::new(&short)),
        Err(Error::Io(_))
    ));

    short = Footer::default().to_bytes().to_vec();
    short[20] = b'Z';
    assert!(matches!(
        PalReader::new(Cursor::new(&short)),
        Err(Error::InvalidMagic)
    ));
}
