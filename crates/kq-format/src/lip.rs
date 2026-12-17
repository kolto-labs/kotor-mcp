//! Query adapter for the shared Odyssey LIP codec.

use std::path::Path;

pub use odyssey_formats::lip::{sniff, Keyframe, LipFile as Lip, Shape};

use crate::error::Result;
use crate::shared::format_error;

pub fn read(data: &[u8], path: &Path) -> Result<Lip> {
    // KQ adds a path to the shared error, so pass a short label to the codec.
    Lip::parse(data, "resource").map_err(|err| format_error(err, path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn reads_keyframes() {
        let mut data = b"LIP V1.0".to_vec();
        data.extend_from_slice(&1.5f32.to_le_bytes());
        data.extend_from_slice(&2u32.to_le_bytes());
        data.extend_from_slice(&0.0f32.to_le_bytes());
        data.push(3);
        data.extend_from_slice(&0.5f32.to_le_bytes());
        data.push(7);
        let l = read(&data, Path::new("line.lip")).unwrap();
        assert_eq!(l.length, 1.5);
        assert_eq!(l.keyframes.len(), 2);
        assert_eq!(l.keyframes[1].shape.0, 7);
    }
}
