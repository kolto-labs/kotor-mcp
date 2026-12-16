//! Typed JSON authoring input for Odyssey module navigation.

pub use odyssey_formats::pth::PathGraph;
use odyssey_formats::pth::Point;
use serde::Deserialize;

/// Points in file order. Each outgoing edge uses a zero-based point index.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathSource {
    pub points: Vec<PathPoint>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathPoint {
    pub position: [f32; 2],
    #[serde(default)]
    pub destinations: Vec<u32>,
}

impl From<PathSource> for PathGraph {
    fn from(source: PathSource) -> Self {
        Self {
            points: source
                .points
                .into_iter()
                .map(|point| Point {
                    position: point.position,
                    destinations: point.destinations,
                })
                .collect(),
        }
    }
}
