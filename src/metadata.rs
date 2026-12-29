//! Archive-level metadata stored in the CBOR index of a `.pal` file.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::track::Track;

/// Top-level metadata map serialized as CBOR in a `.pal` archive's index region.
///
/// Holds the archive's display name, optional description, the ordered list
/// of [`Track`] index entries pointing into the audio blob region, and
/// optional named playlists mapping playlist names to ordered track indices.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    name: String,
    description: Option<String>,
    tracks: Vec<Track>,

    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    playlists: BTreeMap<String, Vec<usize>>,
}

impl Metadata {
    /// Creates a new [`Metadata`] with the given archive name, no description,
    /// an empty track list, and no playlists.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Default::default()
        }
    }

    /// Returns the archive's display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the optional archive description, if set.
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Returns all named playlists mapping playlist names to ordered indices
    /// into [`Self::tracks`].
    pub fn playlists(&self) -> &BTreeMap<String, Vec<usize>> {
        &self.playlists
    }

    /// Returns the ordered track indices for the playlist named `name`, if present.
    pub fn playlist(&self, name: &str) -> Option<&[usize]> {
        self.playlists.get(name).map(Vec::as_slice)
    }

    /// Returns a mutable reference to the track index list for the playlist named `name`, if present.
    pub fn playlist_mut(&mut self, name: &str) -> Option<&mut Vec<usize>> {
        self.playlists.get_mut(name)
    }

    /// Resolves the [`Track`] entries referenced by the playlist named `name`, in playlist order.
    ///
    /// Returns `None` if no playlist with `name` exists or if any referenced
    /// track index is out of bounds (`index >= self.tracks().len()`).
    pub fn playlist_tracks(&self, name: &str) -> Option<Vec<&Track>> {
        self.playlists
            .get(name)?
            .iter()
            .map(|&idx| self.tracks.get(idx))
            .collect()
    }

    /// Replaces the archive's display name.
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
    }

    /// Sets or clears the optional archive description.
    pub fn set_description(&mut self, description: impl Into<Option<String>>) {
        self.description = description.into();
    }

    /// Replaces the full map of named playlists.
    pub fn set_playlists(&mut self, playlists: impl Into<BTreeMap<String, Vec<usize>>>) {
        self.playlists = playlists.into();
    }

    /// Returns a slice of all indexed [`Track`] entries in archive order.
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// Replaces the full list of indexed [`Track`] entries.
    pub fn set_tracks(&mut self, tracks: impl Into<Vec<Track>>) {
        self.tracks = tracks.into();
    }

    /// Appends a [`Track`] entry to the end of the index.
    pub fn push_track(&mut self, track: Track) {
        self.tracks.push(track);
    }

    /// Removes the [`Track`] entry at `index` and updates playlist references.
    ///
    /// Any playlist entry equal to `index` is removed, and entries greater than
    /// `index` are decremented by `1` so they continue referencing the same tracks.
    /// Empty playlists are retained.
    ///
    /// # Panics
    ///
    /// Panics if `index >= self.tracks().len()`.
    pub fn remove_track(&mut self, index: usize) {
        self.tracks.remove(index);
        for track_indices in self.playlists.values_mut() {
            track_indices.retain(|&track_index| track_index != index);
            for track_index in track_indices.iter_mut() {
                if *track_index > index {
                    *track_index -= 1;
                }
            }
        }
    }

    /// Inserts or replaces a named playlist with the given ordered track indices.
    ///
    /// Track indices correspond to 0-based positions in [`Self::tracks`].
    pub fn push_playlist(&mut self, name: impl Into<String>, value: &[usize]) {
        self.playlists.insert(name.into(), value.into());
    }

    /// Appends `track_index` to the playlist named `name`, creating the playlist if absent.
    pub fn push_to_playlist(&mut self, name: impl Into<String>, track_index: usize) {
        self.playlists
            .entry(name.into())
            .or_default()
            .push(track_index);
    }

    /// Removes and returns the track index list for the playlist named `name`, if present.
    pub fn remove_playlist(&mut self, name: &str) -> Option<Vec<usize>> {
        self.playlists.remove(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserialize_without_playlists_defaults_to_empty() {
        let mut buf = Vec::new();
        let meta = Metadata::new("Legacy");
        ciborium::into_writer(&meta, &mut buf).unwrap();

        let map: ciborium::Value = ciborium::from_reader(&buf[..]).unwrap();
        let entries = map.as_map().unwrap();
        assert!(
            entries
                .iter()
                .all(|(k, _)| k.as_text() != Some("playlists"))
        );

        let decoded: Metadata = ciborium::from_reader(&buf[..]).unwrap();
        assert_eq!(decoded, meta);
        assert!(decoded.playlists().is_empty());
    }

    #[test]
    fn playlist_roundtrip_and_helpers() {
        let mut meta = Metadata::new("Archive");
        meta.push_track(Track::new("A"));
        meta.push_track(Track::new("B"));
        meta.push_track(Track::new("C"));

        meta.push_playlist("Favorites", &[2, 0]);
        meta.push_to_playlist("Favorites", 1);
        meta.push_to_playlist("Chill", 1);

        let mut buf = Vec::new();
        ciborium::into_writer(&meta, &mut buf).unwrap();
        let decoded: Metadata = ciborium::from_reader(&buf[..]).unwrap();
        assert_eq!(decoded, meta);
        assert_eq!(decoded.playlist("Favorites"), Some(&[2, 0, 1][..]));
        assert_eq!(
            decoded
                .playlist_tracks("Favorites")
                .unwrap()
                .iter()
                .map(|t| t.title())
                .collect::<Vec<_>>(),
            vec!["C", "A", "B"]
        );

        let removed = meta.remove_playlist("Chill");
        assert_eq!(removed, Some(vec![1]));
        assert_eq!(meta.playlist("Chill"), None);
    }

    #[test]
    fn remove_track_updates_playlist_indices() {
        let mut meta = Metadata::new("Archive");
        meta.push_track(Track::new("A"));
        meta.push_track(Track::new("B"));
        meta.push_track(Track::new("C"));

        meta.push_playlist("Mix", &[0, 1, 1, 2]);
        meta.push_playlist("OnlyB", &[1]);

        meta.remove_track(1);

        assert_eq!(meta.tracks().len(), 2);
        assert_eq!(meta.playlist("Mix"), Some(&[0, 1][..]));
        assert_eq!(meta.playlist("OnlyB"), Some(&[][..]));
        assert_eq!(
            meta.playlist_tracks("Mix")
                .unwrap()
                .iter()
                .map(|t| t.title())
                .collect::<Vec<_>>(),
            vec!["A", "C"]
        );
    }

    #[test]
    fn playlist_tracks_returns_none_for_out_of_bounds() {
        let mut meta = Metadata::new("Archive");
        meta.push_track(Track::new("A"));
        meta.push_playlist("Bad", &[0, 5]);

        assert_eq!(meta.playlist_tracks("Bad"), None);
        assert_eq!(meta.playlist_tracks("Missing"), None);
    }

    #[test]
    fn new_and_default_state() {
        let meta = Metadata::new("My Archive");
        assert_eq!(meta.name(), "My Archive");
        assert_eq!(meta.description(), None);
        assert!(meta.tracks().is_empty());
        assert!(meta.playlists().is_empty());
    }

    #[test]
    fn accessors_and_mutators() {
        let mut meta = Metadata::new("Initial");
        meta.set_name("Renamed");
        assert_eq!(meta.name(), "Renamed");

        meta.set_description("Some notes".to_string());
        assert_eq!(meta.description(), Some("Some notes"));
        meta.set_description(None);
        assert_eq!(meta.description(), None);

        meta.set_tracks(vec![Track::new("One"), Track::new("Two")]);
        assert_eq!(meta.tracks().len(), 2);

        let mut playlists = BTreeMap::new();
        playlists.insert("Queue".to_string(), vec![0]);
        meta.set_playlists(playlists);
        assert_eq!(meta.playlist("Queue"), Some(&[0][..]));

        meta.playlist_mut("Queue").unwrap().push(1);
        assert_eq!(meta.playlist("Queue"), Some(&[0, 1][..]));
        assert_eq!(meta.playlist_mut("Missing"), None);

        // push_playlist replaces an existing playlist with the same name.
        meta.push_playlist("Queue", &[1]);
        assert_eq!(meta.playlist("Queue"), Some(&[1][..]));
    }

    #[test]
    fn cbor_serializes_null_description_and_sorted_playlists() {
        let mut meta = Metadata::new("Wire");
        meta.push_track(Track::new("A"));
        meta.push_playlist("Zed", &[]);
        meta.push_playlist("Alpha", &[0]);

        let mut buf = Vec::new();
        ciborium::into_writer(&meta, &mut buf).unwrap();

        let map: ciborium::Value = ciborium::from_reader(&buf[..]).unwrap();
        let entries = map.as_map().unwrap();

        let description = entries
            .iter()
            .find(|(k, _)| k.as_text() == Some("description"))
            .expect("description key must always be serialized");
        assert_eq!(description.1, ciborium::Value::Null);

        let playlists = entries
            .iter()
            .find(|(k, _)| k.as_text() == Some("playlists"))
            .expect("non-empty playlists map must be serialized")
            .1
            .as_map()
            .unwrap();
        let playlist_keys: Vec<&str> = playlists
            .iter()
            .map(|(k, _)| k.as_text().unwrap())
            .collect();
        assert_eq!(playlist_keys, vec!["Alpha", "Zed"]);

        let decoded: Metadata = ciborium::from_reader(&buf[..]).unwrap();
        assert_eq!(decoded, meta);
    }

    #[test]
    fn remove_track_first_and_last_updates_indices() {
        let mut meta = Metadata::new("Archive");
        meta.push_track(Track::new("A"));
        meta.push_track(Track::new("B"));
        meta.push_track(Track::new("C"));
        meta.push_playlist("All", &[0, 1, 2]);

        meta.remove_track(0);
        assert_eq!(meta.playlist("All"), Some(&[0, 1][..]));
        assert_eq!(meta.tracks()[0].title(), "B");

        meta.remove_track(1);
        assert_eq!(meta.playlist("All"), Some(&[0][..]));
        assert_eq!(meta.tracks()[0].title(), "B");
    }

    #[test]
    #[should_panic]
    fn remove_track_out_of_bounds_panics() {
        let mut meta = Metadata::new("Archive");
        meta.remove_track(0);
    }
}
