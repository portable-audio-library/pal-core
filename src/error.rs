//! Error and result types returned by `pal-core` operations.

/// Errors that can occur when reading, writing, or parsing `.pal` archives.
#[derive(thiserror::Error, Debug)]
pub enum Error {
    /// The trailing 24-byte footer did not end with the expected `b"PAL2"` magic bytes.
    #[error("Magic bytes are invalid or not found.")]
    InvalidMagic,
    /// An underlying `std::io` operation failed (seeking, reading, writing, or copying).
    #[error("An IO error occurred.")]
    Io(#[from] std::io::Error),
    /// Serializing [`crate::metadata::Metadata`] into CBOR failed.
    #[error("Ciborium serialization error")]
    CiboriumSerError(#[from] ciborium::ser::Error<std::io::Error>),
    /// Deserializing [`crate::metadata::Metadata`] from CBOR failed.
    #[error("Ciborium deserialization error")]
    CiboriumDeError(#[from] ciborium::de::Error<std::io::Error>),
    /// Probing or reading audio metadata tags via `lofty` failed.
    #[error("File parse error")]
    FileParse(#[from] lofty::error::FileParseError),
    /// A requested track index was outside the bounds of the archive's track list.
    #[error("Out of bounds error")]
    OutOfBounds,
}

/// Convenience alias for results using [`enum@Error`].
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_and_from_io_error() {
        assert_eq!(
            Error::InvalidMagic.to_string(),
            "Magic bytes are invalid or not found."
        );

        let io_err = std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "truncated");
        let err: Error = io_err.into();
        assert!(matches!(err, Error::Io(_)));
        assert_eq!(err.to_string(), "An IO error occurred.");
    }
}
