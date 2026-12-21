use crate::{EditError, Result};
use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};
use serde::Deserialize;

const CAMERA_LIST: &str = "CameraList";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub camera_id: i32,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub field_of_view: f32,
    pub height: f32,
    pub pitch: f32,
    pub mic_range: Option<f32>,
}

/// Append a native camera without changing the existing camera IDs or fields.
pub fn add_camera(area: &mut GffFile, camera: &Camera) -> Result<()> {
    if area.type_name().trim() != "GIT" {
        return Err(list_error("camera placement requires an area GIT"));
    }
    let scalars = [camera.field_of_view, camera.height, camera.pitch];
    if !camera
        .position
        .into_iter()
        .chain(camera.orientation)
        .chain(scalars)
        .chain(camera.mic_range)
        .all(f32::is_finite)
    {
        return Err(EditError::InvalidValue {
            path: CAMERA_LIST.into(),
            expected_type: "finite camera coordinates and settings".into(),
        });
    }

    let mut entry = GffStruct::new();
    entry.type_id = 14;
    for (name, field) in [
        ("CameraID", F::Int(camera.camera_id)),
        ("Position", F::Position(camera.position)),
        ("Orientation", F::Orientation(camera.orientation)),
        ("FieldOfView", F::Float(camera.field_of_view)),
        ("Height", F::Float(camera.height)),
        ("Pitch", F::Float(camera.pitch)),
    ] {
        entry.add_field(GffField::new(name, field));
    }
    if let Some(mic_range) = camera.mic_range {
        entry.add_field(GffField::new("MicRange", F::Float(mic_range)));
    }

    let Some(field) = area.root.field_mut(CAMERA_LIST) else {
        area.root
            .add_field(GffField::new(CAMERA_LIST, F::List(vec![entry])));
        return Ok(());
    };
    let F::List(entries) = &mut field.value else {
        return Err(list_error("expected a camera list"));
    };
    for existing in entries.iter() {
        match existing.field("CameraID").map(|field| &field.value) {
            Some(F::Int(id)) if *id == camera.camera_id => {
                return Err(list_error(&format!("CameraID {id} already exists")));
            }
            Some(F::Int(_)) => {}
            _ => {
                return Err(list_error(
                    "expected a native Int32 CameraID on every camera",
                ))
            }
        }
    }
    entries.push(entry);
    Ok(())
}

fn list_error(message: &str) -> EditError {
    EditError::TypeMismatch {
        path: CAMERA_LIST.into(),
        message: message.into(),
    }
}
