//! Per-track index entries stored within [`crate::metadata::Metadata`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Index entry describing a single raw audio blob inside a `.pal` archive.
///
/// The blob occupies bytes `[index, index + length)` from the beginning of the
/// `.pal` file. Optional string fields (`artist` and `album`) are omitted from
/// the serialized CBOR map when `None`. Arbitrary extension values can be
/// stored in the sorted `extra` map without altering the v1 schema.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    index: u64,
    length: u64,
    title: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    artist: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    album: Option<String>,

    extra: BTreeMap<String, ciborium::Value>,
}

impl Track {
    /// Creates a new [`Track`] entry with the given title and zeroed offset/length.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Default::default()
        }
    }

    /// Returns the starting byte offset of this track's blob in the archive.
    pub fn index(&self) -> u64 {
        self.index
    }

    /// Returns the length of this track's blob in bytes.
    pub fn length(&self) -> u64 {
        self.length
    }

    /// Returns the track title.
    pub fn title(&self) -> &str {
        self.title.as_str()
    }

    /// Returns the optional artist name, if present.
    pub fn artist(&self) -> Option<&str> {
        self.artist.as_deref()
    }

    /// Returns the optional album name, if present.
    pub fn album(&self) -> Option<&str> {
        self.album.as_deref()
    }

    /// Sets the starting byte offset of this track's blob in the archive.
    pub fn set_index(&mut self, index: u64) {
        self.index = index;
    }

    /// Sets the length of this track's blob in bytes.
    pub fn set_length(&mut self, length: u64) {
        self.length = length;
    }

    /// Replaces the track title.
    pub fn set_title(&mut self, title: impl Into<String>) {
        self.title = title.into();
    }

    /// Sets or clears the optional artist name.
    pub fn set_artist(&mut self, artist: impl Into<Option<String>>) {
        self.artist = artist.into();
    }

    /// Sets or clears the optional album name.
    pub fn set_album(&mut self, album: impl Into<Option<String>>) {
        self.album = album.into();
    }

    /// Builder-style setter for [`Self::index`].
    pub fn with_index(mut self, index: u64) -> Self {
        self.index = index;
        self
    }

    /// Builder-style setter for [`Self::length`].
    pub fn with_length(mut self, length: u64) -> Self {
        self.length = length;
        self
    }

    /// Builder-style setter for [`Self::artist`].
    pub fn with_artist(mut self, artist: impl Into<Option<String>>) -> Self {
        self.artist = artist.into();
        self
    }

    /// Builder-style setter for [`Self::album`].
    pub fn with_album(mut self, album: impl Into<Option<String>>) -> Self {
        self.album = album.into();
        self
    }

    /// Returns a shared reference to an extension value by `key`, if present.
    pub fn extra(&self, key: &str) -> Option<&ciborium::Value> {
        self.extra.get(key)
    }

    /// Returns a mutable reference to an extension value by `key`, if present.
    pub fn extra_mut(&mut self, key: &str) -> Option<&mut ciborium::Value> {
        self.extra.get_mut(key)
    }

    /// Inserts or replaces an extension value under `key`, returning any previous value.
    pub fn insert_extra(
        &mut self,
        key: impl Into<String>,
        value: ciborium::Value,
    ) -> Option<ciborium::Value> {
        self.extra.insert(key.into(), value)
    }

    /// Removes and returns the extension value under `key`, if present.
    pub fn remove_extra(&mut self, key: impl Into<String>) -> Option<ciborium::Value> {
        self.extra.remove(&key.into())
    }
}

#[cfg(test)]
mod tests {
    use ciborium::Value;

    use super::*;

    #[test]
    fn new_and_default_state() {
        let track = Track::new("Title");
        assert_eq!(track.index(), 0);
        assert_eq!(track.length(), 0);
        assert_eq!(track.title(), "Title");
        assert_eq!(track.artist(), None);
        assert_eq!(track.album(), None);
        assert_eq!(track.extra("missing"), None);

        let default_track = Track::default();
        assert_eq!(default_track.title(), "");
    }

    #[test]
    fn setters_and_builders() {
        let mut track = Track::new("Initial")
            .with_index(100)
            .with_length(250)
            .with_artist("Artist A".to_string())
            .with_album("Album A".to_string());

        assert_eq!(track.index(), 100);
        assert_eq!(track.length(), 250);
        assert_eq!(track.title(), "Initial");
        assert_eq!(track.artist(), Some("Artist A"));
        assert_eq!(track.album(), Some("Album A"));

        track.set_index(512);
        track.set_length(1024);
        track.set_title("Updated");
        track.set_artist("Artist B".to_string());
        track.set_album(None);

        assert_eq!(track.index(), 512);
        assert_eq!(track.length(), 1024);
        assert_eq!(track.title(), "Updated");
        assert_eq!(track.artist(), Some("Artist B"));
        assert_eq!(track.album(), None);

        track.set_artist(None);
        assert_eq!(track.artist(), None);
    }

    #[test]
    fn extra_map_helpers() {
        let mut track = Track::new("Extras");
        assert_eq!(track.insert_extra("bpm", Value::Integer(128.into())), None);
        assert_eq!(track.extra("bpm"), Some(&Value::Integer(128.into())));

        assert_eq!(
            track.insert_extra("bpm", Value::Integer(140.into())),
            Some(Value::Integer(128.into()))
        );

        if let Some(val) = track.extra_mut("bpm") {
            *val = Value::Integer(150.into());
        }
        assert_eq!(track.extra("bpm"), Some(&Value::Integer(150.into())));
        assert_eq!(track.extra_mut("missing"), None);

        assert_eq!(track.remove_extra("bpm"), Some(Value::Integer(150.into())));
        assert_eq!(track.remove_extra("bpm"), None);
    }

    #[test]
    fn cbor_omits_optional_none_fields_and_keeps_extra() {
        let track = Track::new("Bare").with_index(10).with_length(20);
        let mut buf = Vec::new();
        ciborium::into_writer(&track, &mut buf).unwrap();

        let value: Value = ciborium::from_reader(&buf[..]).unwrap();
        let entries = value.as_map().unwrap();
        let keys: Vec<&str> = entries.iter().map(|(k, _)| k.as_text().unwrap()).collect();

        assert!(keys.contains(&"index"));
        assert!(keys.contains(&"length"));
        assert!(keys.contains(&"title"));
        assert!(keys.contains(&"extra"));
        assert!(!keys.contains(&"artist"));
        assert!(!keys.contains(&"album"));

        let extra = entries
            .iter()
            .find(|(k, _)| k.as_text() == Some("extra"))
            .unwrap()
            .1
            .as_map()
            .unwrap();
        assert!(extra.is_empty());

        let decoded: Track = ciborium::from_reader(&buf[..]).unwrap();
        assert_eq!(decoded, track);
    }

    #[test]
    fn cbor_roundtrip_with_all_fields_and_extra_values() {
        let mut track = Track::new("Full")
            .with_index(42)
            .with_length(999)
            .with_artist("Composer".to_string())
            .with_album("Opus".to_string());
        track.insert_extra("format", Value::Text("flac".to_string()));
        track.insert_extra("rating", Value::Integer(5.into()));
        track.insert_extra("favorite", Value::Bool(true));
        track.insert_extra("tags", Value::Array(vec![Value::Text("live".to_string())]));

        let mut buf = Vec::new();
        ciborium::into_writer(&track, &mut buf).unwrap();

        let decoded: Track = ciborium::from_reader(&buf[..]).unwrap();
        assert_eq!(decoded, track);
    }

    #[test]
    fn deserialize_missing_optional_fields_defaults_to_none() {
        let raw = Value::Map(vec![
            (Value::Text("index".to_string()), Value::Integer(0.into())),
            (Value::Text("length".to_string()), Value::Integer(10.into())),
            (
                Value::Text("title".to_string()),
                Value::Text("Legacy".to_string()),
            ),
            (Value::Text("extra".to_string()), Value::Map(vec![])),
        ]);

        let mut buf = Vec::new();
        ciborium::into_writer(&raw, &mut buf).unwrap();

        let decoded: Track = ciborium::from_reader(&buf[..]).unwrap();
        assert_eq!(decoded.title(), "Legacy");
        assert_eq!(decoded.artist(), None);
        assert_eq!(decoded.album(), None);
    }
}
