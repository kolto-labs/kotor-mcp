//! Native lighting and fog fields in the Odyssey ARE root.

use crate::{EditError, Result};
use odyssey_formats::gff::{FieldValue as F, GffField, GffFile};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lighting {
    pub sun_ambient: Option<[u8; 3]>,
    pub sun_diffuse: Option<[u8; 3]>,
    pub dynamic_ambient: Option<[u8; 3]>,
    pub sun_shadows: Option<bool>,
    pub shadow_opacity: Option<u8>,
    pub sun_fog: Option<Fog>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fog {
    pub enabled: bool,
    pub near: f32,
    pub far: f32,
    pub color: [u8; 3],
}

fn color([red, green, blue]: [u8; 3]) -> F {
    F::Dword(u32::from_le_bytes([red, green, blue, 0]))
}

/// Apply the supplied lighting fields to the ARE without changing its other settings.
pub fn set_area_lighting(area: &mut GffFile, lighting: &Lighting) -> Result<()> {
    if area.type_name().trim() != "ARE" {
        return Err(EditError::TypeMismatch {
            path: "lighting".into(),
            message: "area lighting requires an area ARE".into(),
        });
    }

    let mut fields = vec![
        ("SunAmbientColor", lighting.sun_ambient.map(color)),
        ("SunDiffuseColor", lighting.sun_diffuse.map(color)),
        ("DynAmbientColor", lighting.dynamic_ambient.map(color)),
        (
            "SunShadows",
            lighting.sun_shadows.map(|on| F::Byte(u8::from(on))),
        ),
        ("ShadowOpacity", lighting.shadow_opacity.map(F::Byte)),
    ];
    if let Some(fog) = &lighting.sun_fog {
        if !(fog.near.is_finite() && fog.far.is_finite())
            || fog.near < 0.0
            || fog.far < 0.0
            || (fog.enabled && fog.far <= fog.near)
        {
            return Err(EditError::InvalidValue {
                path: "sun_fog".into(),
                expected_type:
                    "finite nonnegative distances with far greater than near when fog is enabled"
                        .into(),
            });
        }
        fields.extend([
            ("SunFogOn", Some(F::Byte(u8::from(fog.enabled)))),
            ("SunFogNear", Some(F::Float(fog.near))),
            ("SunFogFar", Some(F::Float(fog.far))),
            ("SunFogColor", Some(color(fog.color))),
        ]);
    }
    if fields.iter().all(|(_, value)| value.is_none()) {
        return Err(EditError::InvalidValue {
            path: "lighting".into(),
            expected_type: "at least one area lighting setting".into(),
        });
    }
    for (label, value) in fields {
        if let Some(value) = value {
            if let Some(field) = area.root.field_mut(label) {
                field.value = value;
            } else {
                area.root.add_field(GffField::new(label, value));
            }
        }
    }
    Ok(())
}
