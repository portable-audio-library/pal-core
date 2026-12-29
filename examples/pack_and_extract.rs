//! Pack audio files from a directory into a `.pal` archive, inspect its
//! metadata and footer, then extract every track back out to disk.
//!
//! Defaults match the local scratch workflow (`test_env`, `test_env/test.pal`,
//! `test_env/out`). You can override them with positional arguments:
//!
//! ```sh
//! cargo run --example pack_and_extract -- [input_dir] [archive_path] [output_dir]
//! ```

use std::{
    env,
    error::Error,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

use ciborium::Value;
use pal_core::{PalReader, PalWriter};

const AUDIO_EXTENSIONS: &[&str] = &[
    "aac", "aiff", "ape", "dff", "dsf", "flac", "m4a", "m4b", "mp1", "mp2", "mp3", "mp4", "mpc",
    "ogg", "opus", "spx", "wav", "wv",
];

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let input_dir = PathBuf::from(args.first().map(String::as_str).unwrap_or("test_env"));
    let archive_path = PathBuf::from(
        args.get(1)
            .map(String::as_str)
            .unwrap_or("test_env/test.pal"),
    );
    let output_dir = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("test_env/out"));

    if !input_dir.is_dir() {
        return Err(format!(
            "Input directory '{}' does not exist. Usage: cargo run --example pack_and_extract -- [input_dir] [archive_path] [output_dir]",
            input_dir.display()
        )
        .into());
    }

    pack(&input_dir, &archive_path)?;
    extract(&archive_path, &output_dir)?;

    Ok(())
}

fn is_supported_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| AUDIO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | '\0') {
                '_'
            } else {
                c
            }
        })
        .collect()
}

fn pack(input_dir: &Path, archive_path: &Path) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = archive_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let mut files: Vec<PathBuf> = input_dir
        .read_dir()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_supported_audio(path))
        .collect();
    files.sort();

    let writer = File::create(archive_path)?;
    let mut pal_writer = PalWriter::new("Test", writer);

    for path in &files {
        let audio_file = File::open(path)?;
        pal_writer.add_track(audio_file)?;

        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let mut tracks = pal_writer.metadata().tracks().to_vec();
            if let Some(last) = tracks.last_mut() {
                last.insert_extra("extension", Value::Text(ext.to_ascii_lowercase()));
            }
            pal_writer.metadata_mut().set_tracks(tracks);
        }
    }

    pal_writer.write()?;
    println!(
        "Packed {} track(s) into '{}'",
        files.len(),
        archive_path.display()
    );

    Ok(())
}

fn extract(archive_path: &Path, output_dir: &Path) -> Result<(), Box<dyn Error>> {
    let reader = File::open(archive_path)?;
    let mut pal_reader = PalReader::new(reader)?;

    println!("{:#?}", pal_reader.metadata());
    println!("{:#?}", pal_reader.footer());

    fs::create_dir_all(output_dir)?;

    let tracks = pal_reader.metadata().tracks().to_vec();
    for (idx, track) in tracks.iter().enumerate() {
        let mut buf = vec![0u8; track.length() as usize];
        pal_reader.get_track_blob(track, &mut buf)?;

        let ext = track
            .extra("extension")
            .and_then(Value::as_text)
            .unwrap_or("mp3");
        let base_name = sanitize_filename(track.title());
        let out_path = output_dir.join(format!("{idx:02}_{base_name}.{ext}"));

        let mut out_file = File::create(&out_path)?;
        out_file.write_all(&buf)?;
    }

    println!(
        "Extracted {} track(s) into '{}'",
        tracks.len(),
        output_dir.display()
    );

    Ok(())
}
