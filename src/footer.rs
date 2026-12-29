//! Fixed-size trailing footer (`PAL2`) for `.pal` archive files.
//!
//! Every `.pal` file ends with a 24-byte little-endian footer locating the
//! CBOR metadata index immediately preceding it:
//!
//! | Offset | Size | Field |
//! | ------ | ---- | ----- |
//! | `0..8` | 8 | `index_offset` (`u64` LE) |
//! | `8..16` | 8 | `index_length` (`u64` LE) |
//! | `16` | 1 | `version` (`u8`) |
//! | `17` | 1 | `flags` (`u8`) |
//! | `18..20` | 2 | reserved (`0x00, 0x00`) |
//! | `20..24` | 4 | magic (`b"PAL2"`) |

use crate::error::{Error, Result};

/// Exact byte length of an encoded [`Footer`].
pub const FOOTER_SIZE: usize = 24;

/// Magic signature occupying the last 4 bytes of every valid `.pal` file.
pub const MAGIC: &[u8; 4] = b"PAL2";

/// Trailing 24-byte footer locating the CBOR metadata index in a `.pal` archive.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Footer {
    /// Byte offset from the start of the file where the CBOR metadata index begins.
    pub index_offset: u64,
    /// Exact byte length of the serialized CBOR metadata index.
    pub index_length: u64,
    /// Format version byte (see [`crate::VERSION`]).
    pub version: u8,
    /// Bitfield reserved for format flags (defaults to `0`).
    pub flags: u8,
}

impl Footer {
    /// Encodes this footer into its exact 24-byte little-endian wire representation.
    pub fn to_bytes(&self) -> [u8; FOOTER_SIZE] {
        let mut buf = [0u8; FOOTER_SIZE];
        buf[0..8].copy_from_slice(&self.index_offset.to_le_bytes());
        buf[8..16].copy_from_slice(&self.index_length.to_le_bytes());
        buf[16] = self.version;
        buf[17] = self.flags;
        // buf[18..20] are zero-initialized reserved bytes between flags and magic.
        buf[20..24].copy_from_slice(MAGIC);

        buf
    }

    /// Decodes a 24-byte little-endian slice into a [`Footer`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidMagic`] if bytes `20..24` do not match [`MAGIC`].
    pub fn from_bytes(bytes: [u8; FOOTER_SIZE]) -> Result<Self> {
        if &bytes[20..24] != MAGIC {
            return Err(Error::InvalidMagic);
        }

        // Fixed-width slice lengths match [u8; 8] for little-endian u64 decoding.
        Ok(Self {
            index_offset: u64::from_le_bytes(bytes[0..8].try_into().unwrap()),
            index_length: u64::from_le_bytes(bytes[8..16].try_into().unwrap()),
            version: bytes[16],
            flags: bytes[17],
        })
    }
}

impl From<Footer> for [u8; FOOTER_SIZE] {
    fn from(value: Footer) -> Self {
        value.to_bytes()
    }
}

/// Decodes a raw 24-byte footer array.
///
/// # Panics
///
/// Panics if the magic bytes do not match [`MAGIC`]. For untrusted input, use
/// [`Footer::from_bytes`] instead.
impl From<[u8; FOOTER_SIZE]> for Footer {
    fn from(value: [u8; FOOTER_SIZE]) -> Self {
        Self::from_bytes(value).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_footer_values() {
        let footer = Footer::default();
        assert_eq!(footer.index_offset, 0);
        assert_eq!(footer.index_length, 0);
        assert_eq!(footer.version, 0);
        assert_eq!(footer.flags, 0);
    }

    #[test]
    fn to_bytes_matches_wire_layout() {
        let footer = Footer {
            index_offset: 0x0102_0304_0506_0708,
            index_length: 0x1112_1314_1516_1718,
            version: 1,
            flags: 0xA5,
        };

        let bytes = footer.to_bytes();
        assert_eq!(bytes.len(), FOOTER_SIZE);
        assert_eq!(&bytes[0..8], &0x0102_0304_0506_0708u64.to_le_bytes());
        assert_eq!(&bytes[8..16], &0x1112_1314_1516_1718u64.to_le_bytes());
        assert_eq!(bytes[16], 1);
        assert_eq!(bytes[17], 0xA5);
        assert_eq!(&bytes[18..20], &[0x00, 0x00]);
        assert_eq!(&bytes[20..24], MAGIC);
    }

    #[test]
    fn roundtrip_and_boundary_values() {
        let cases = [
            Footer::default(),
            Footer {
                index_offset: u64::MAX,
                index_length: u64::MAX,
                version: u8::MAX,
                flags: u8::MAX,
            },
            Footer {
                index_offset: 4096,
                index_length: 512,
                version: crate::VERSION,
                flags: 0b0000_0101,
            },
        ];

        for footer in cases {
            let decoded = Footer::from_bytes(footer.to_bytes()).unwrap();
            assert_eq!(decoded, footer);
        }
    }

    #[test]
    fn from_bytes_ignores_reserved_bytes() {
        let footer = Footer {
            index_offset: 128,
            index_length: 64,
            version: 1,
            flags: 2,
        };
        let mut bytes = footer.to_bytes();
        bytes[18] = 0xDE;
        bytes[19] = 0xAD;

        let decoded = Footer::from_bytes(bytes).unwrap();
        assert_eq!(decoded, footer);
    }

    #[test]
    fn from_bytes_rejects_invalid_magic() {
        let valid = Footer::default().to_bytes();

        for bad_magic in [b"PAL1", b"pal2", b"XXXX", &[0u8; 4]] {
            let mut bytes = valid;
            bytes[20..24].copy_from_slice(bad_magic);
            assert!(matches!(
                Footer::from_bytes(bytes),
                Err(Error::InvalidMagic)
            ));
        }
    }

    #[test]
    fn from_trait_conversions() {
        let footer = Footer {
            index_offset: 99,
            index_length: 42,
            version: 1,
            flags: 3,
        };
        let bytes: [u8; FOOTER_SIZE] = footer.into();
        let decoded = Footer::from(bytes);
        assert_eq!(decoded, footer);
    }

    #[test]
    #[should_panic]
    fn from_array_panics_on_invalid_magic() {
        let mut bytes = Footer::default().to_bytes();
        bytes[23] = b'9';
        let _ = Footer::from(bytes);
    }
}
