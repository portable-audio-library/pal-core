//! Editing `.pal` archives via a queued sequence of track actions.
//!
//! [`ActionExecuter`] reads tracks from an existing archive with [`PalReader`],
//! lets callers queue, undo, and redo [`Action`] operations, and writes the
//! resulting archive to a new writer with [`PalWriter`] when
//! [`ActionExecuter::execute`] is called.

use std::io::{Cursor, Read, Seek, Write};

use crate::{
    PalReader, PalWriter,
    error::{Error, Result},
    track::Track,
};

/// A single edit operation queued on an [`ActionExecuter`].
pub enum Action<R: Read> {
    /// Copies the track at the given index verbatim from the source archive.
    Keep(usize),
    /// Replaces the audio blob of the track at the given index while keeping its existing [`Track`] metadata.
    Replace(usize, R),
    /// Drops the track at the given index (no-op when writing the output archive).
    Delete(usize),
    /// Appends a new track using the provided [`Track`] metadata and raw audio stream.
    Insert(Track, R),
    /// Appends a new track, probing its metadata tags from the audio stream via [`PalWriter::add_track`].
    InsertNoTags(R),
}

/// Queues and executes edit [`Action`]s to produce a new `.pal` archive from an existing one.
///
/// Supports basic undo/redo stacks before committing the edits with
/// [`ActionExecuter::execute`].
pub struct ActionExecuter<R: Read + Seek, W: Write, S: Read + Seek> {
    actions: Vec<Action<S>>,
    undo_actions: Vec<Action<S>>,
    reader: PalReader<R>,
    writer: PalWriter<W>,
}

impl<R: Read + Seek, W: Write, S: Read + Seek> ActionExecuter<R, W, S> {
    /// Opens the source archive from `reader` and prepares a [`PalWriter`] targeting `writer`
    /// with the same archive name.
    ///
    /// # Errors
    ///
    /// Returns any error produced by [`PalReader::new`] if the source archive
    /// footer or metadata index cannot be read.
    pub fn new(reader: R, writer: W) -> Result<Self> {
        let reader = PalReader::new(reader)?;
        let name = reader.metadata().name().to_string();

        Ok(Self {
            actions: vec![],
            undo_actions: vec![],
            reader,
            writer: PalWriter::new(name, writer),
        })
    }

    /// Appends an action to the execution queue and clears the redo stack.
    pub fn push_action(&mut self, action: Action<S>) {
        self.actions.push(action);
        self.undo_actions = vec![];
    }

    /// Moves the most recently pushed action onto the undo stack, if any.
    pub fn undo(&mut self) {
        match self.actions.pop() {
            Some(action) => self.undo_actions.push(action),
            None => (),
        }
    }

    /// Restores the most recently undone action back onto the execution queue, if any.
    pub fn redo(&mut self) {
        match self.undo_actions.pop() {
            Some(action) => self.actions.push(action),
            None => (),
        }
    }

    /// Clears all queued actions.
    pub fn empty_action(&mut self) {
        self.actions = vec![];
    }

    /// Clears the redo stack of undone actions.
    pub fn empty_undo_action(&mut self) {
        self.undo_actions = vec![];
    }

    /// Runs every queued action in order and finalizes the output archive.
    ///
    /// # Errors
    ///
    /// Returns [`Error::OutOfBounds`] if a referenced track index does not
    /// exist in the source archive, or any I/O, parsing, or serialization error
    /// encountered while reading or writing tracks and metadata.
    pub fn execute(mut self) -> Result<()> {
        let actions = std::mem::take(&mut self.actions);

        for action in actions {
            self.execute_action(action)?;
        }

        self.writer.write()?;

        Ok(())
    }

    /// Applies a single [`Action`] to the underlying [`PalWriter`].
    fn execute_action(&mut self, action: Action<S>) -> Result<()> {
        match action {
            Action::Keep(idx) => {
                let track = self
                    .reader
                    .metadata
                    .tracks()
                    .get(idx)
                    .ok_or(Error::OutOfBounds)?
                    .clone();

                let mut source = vec![0u8; track.length() as usize];
                self.reader.get_track_blob(&track, &mut source)?;

                self.writer.add_track_raw(Cursor::new(source), track)?;
            }
            Action::Replace(idx, source) => {
                let track = self
                    .reader
                    .metadata()
                    .tracks()
                    .get(idx)
                    .ok_or(Error::OutOfBounds)?
                    .clone();

                self.writer.add_track_raw(source, track)?;
            }
            Action::Delete(_) => (),
            Action::Insert(track, source) => self.writer.add_track_raw(source, track)?,
            Action::InsertNoTags(source) => self.writer.add_track(source)?,
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn build_sample_pal() -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        let mut writer = PalWriter::new("demo", &mut buf);
        writer
            .add_track_raw(Cursor::new(b"audio-a".as_slice()), Track::default())
            .unwrap();
        writer
            .add_track_raw(Cursor::new(b"audio-b".as_slice()), Track::default())
            .unwrap();
        writer.write().unwrap();
        buf.into_inner()
    }

    #[test]
    fn keep_delete_and_insert_roundtrip() {
        let input = build_sample_pal();
        let mut output = Cursor::new(Vec::new());

        let mut exec = ActionExecuter::new(Cursor::new(input), &mut output).unwrap();
        exec.push_action(Action::Keep(1));
        exec.push_action(Action::Delete(0));
        exec.push_action(Action::Insert(
            Track::default(),
            Cursor::new(b"audio-c".as_slice()),
        ));
        exec.undo(); // drops Insert
        exec.redo(); // brings it back
        exec.execute().unwrap();

        let reader = PalReader::new(Cursor::new(output.into_inner())).unwrap();
        assert_eq!(reader.metadata().tracks().len(), 2);
    }
}
