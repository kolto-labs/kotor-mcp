//! Calibration fields in the native Odyssey ARE Map struct.

use crate::{EditError, Result};
use kq_index::Game;
use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calibration {
    pub north_axis: NorthAxis,
    pub resolution_x: i32,
    pub zoom: i32,
    pub world_points: [[f32; 2]; 2],
    pub map_points: MapPoints,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NorthAxis {
    PositiveY,
    NegativeY,
    PositiveX,
    NegativeX,
}

impl NorthAxis {
    fn wire_value(self) -> i32 {
        match self {
            Self::PositiveY => 0,
            Self::NegativeY => 1,
            Self::PositiveX => 2,
            Self::NegativeX => 3,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "units", rename_all = "snake_case", deny_unknown_fields)]
pub enum MapPoints {
    Normalized { game: Game, points: [[f32; 2]; 2] },
    Pixels { points: [[i32; 2]; 2] },
}

fn invalid(path: &str, expected: &str) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: expected.into(),
    }
}

fn normalized_pixel(value: f32, dimension: f32) -> Result<i32> {
    let pixel = f64::from((value * dimension + 0.5).floor());
    if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&pixel) {
        return Err(invalid(
            "map_points",
            "finite coordinates representable in engine pixels",
        ));
    }
    Ok(pixel as i32)
}

impl MapPoints {
    fn fields(&self, enabled: bool) -> Result<[F; 4]> {
        let (pixels, values) = match *self {
            Self::Normalized {
                game,
                points: [[x1, y1], [x2, y2]],
            } => {
                let [width, height] = match game {
                    Game::K1 => [440.0, 256.0],
                    Game::K2 => [708.0, 354.0],
                };
                (
                    [
                        [normalized_pixel(x1, width)?, normalized_pixel(y1, height)?],
                        [normalized_pixel(x2, width)?, normalized_pixel(y2, height)?],
                    ],
                    [F::Float(x1), F::Float(y1), F::Float(x2), F::Float(y2)],
                )
            }
            Self::Pixels {
                points: [[x1, y1], [x2, y2]],
            } => (
                [[x1, y1], [x2, y2]],
                [F::Int(x1), F::Int(y1), F::Int(x2), F::Int(y2)],
            ),
        };
        if enabled
            && pixels[0]
                .iter()
                .zip(pixels[1])
                .any(|(&first, second)| second.checked_sub(first).is_none_or(|delta| delta == 0))
        {
            return Err(invalid(
                "map_points",
                "distinct pixel anchors along both axes",
            ));
        }
        Ok(values)
    }
}

/// Replace the calibration fields without changing the Map struct ID or unrelated fields.
pub fn set_area_map(area: &mut GffFile, calibration: &Calibration) -> Result<()> {
    if area.type_name().trim() != "ARE" {
        return Err(EditError::TypeMismatch {
            path: "Map".into(),
            message: "map calibration requires an area ARE".into(),
        });
    }
    if calibration.resolution_x < 0 {
        return Err(invalid(
            "resolution_x",
            "a nonnegative horizontal exploration resolution",
        ));
    }
    if calibration.zoom < 1 {
        return Err(invalid("zoom", "a positive map zoom"));
    }
    let enabled = calibration.resolution_x != 0;
    let [[wx1, wy1], [wx2, wy2]] = calibration.world_points;
    if ![wx1, wy1, wx2, wy2].iter().all(|value| value.is_finite())
        || (enabled
            && [wx2 - wx1, wy2 - wy1]
                .iter()
                .any(|delta| *delta == 0.0 || !delta.is_finite()))
    {
        return Err(invalid(
            "world_points",
            "finite world anchors distinct along both enabled axes",
        ));
    }

    let [mx1, my1, mx2, my2] = calibration.map_points.fields(enabled)?;
    let mut new_map = GffStruct::new();
    let map = match area.root.field_mut("Map") {
        Some(field) => {
            let F::Struct(map) = &mut field.value else {
                return Err(EditError::TypeMismatch {
                    path: "Map".into(),
                    message: "expected a nested Map structure".into(),
                });
            };
            map
        }
        None => &mut new_map,
    };
    for (label, value) in [
        ("NorthAxis", F::Int(calibration.north_axis.wire_value())),
        ("MapResX", F::Int(calibration.resolution_x)),
        ("MapZoom", F::Int(calibration.zoom)),
        ("WorldPt1X", F::Float(wx1)),
        ("WorldPt1Y", F::Float(wy1)),
        ("WorldPt2X", F::Float(wx2)),
        ("WorldPt2Y", F::Float(wy2)),
        ("MapPt1X", mx1),
        ("MapPt1Y", my1),
        ("MapPt2X", mx2),
        ("MapPt2Y", my2),
    ] {
        if let Some(field) = map.field_mut(label) {
            field.value = value;
        } else {
            map.add_field(GffField::new(label, value));
        }
    }
    if !new_map.is_empty() {
        area.root
            .add_field(GffField::new("Map", F::Struct(new_map)));
    }
    Ok(())
}
