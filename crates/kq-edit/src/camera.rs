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

    let entry = camera_row(camera);
    let Some(field) = area.root.field_mut(CAMERA_LIST) else {
        area.root
            .add_field(GffField::new(CAMERA_LIST, F::List(vec![entry])));
        return Ok(());
    };
    let F::List(entries) = &mut field.value else {
        return Err(list_error("expected a camera list"));
    };
    for existing in entries.iter() {
        match camera_id(existing) {
            Some(id) if id == camera.camera_id => {
                return Err(list_error(&format!("CameraID {id} already exists")));
            }
            Some(_) => {}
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

pub(crate) fn camera_row(camera: &Camera) -> GffStruct {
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
    entry
}

fn list_error(message: &str) -> EditError {
    EditError::TypeMismatch {
        path: CAMERA_LIST.into(),
        message: message.into(),
    }
}

/// Static camera references in a DLG, resolved against one explicit area GIT.
#[derive(serde::Serialize)]
pub struct DialogueCameraCheck {
    pub valid: bool,
    pub references: Vec<DialogueCameraReference>,
    pub invalid_camera_rows: Vec<usize>,
    pub duplicate_camera_ids: Vec<i32>,
}

#[derive(serde::Serialize)]
pub struct DialogueCameraReference {
    pub entry: usize,
    pub camera_id: Option<i32>,
    pub status: CameraReferenceStatus,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraReferenceStatus {
    Found,
    Missing,
    Ambiguous,
    InvalidId,
}

impl std::fmt::Display for CameraReferenceStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Found => "found",
            Self::Missing => "missing",
            Self::Ambiguous => "ambiguous",
            Self::InvalidId => "invalid ID",
        })
    }
}

pub fn check_dialogue_cameras(dialogue: &GffFile, area: &GffFile) -> Result<DialogueCameraCheck> {
    if area.type_name().trim() != "GIT" {
        return Err(list_error("camera lookup requires an area GIT"));
    }
    if dialogue.type_name().trim() != "DLG" {
        return Err(EditError::TypeMismatch {
            path: "EntryList".into(),
            message: "camera references require a DLG".into(),
        });
    }

    let mut counts = std::collections::BTreeMap::<i32, usize>::new();
    let mut invalid_camera_rows = Vec::new();
    for (index, row) in optional_list(area, CAMERA_LIST)?.iter().enumerate() {
        if let Some(id) = camera_id(row) {
            *counts.entry(id).or_default() += 1;
        } else {
            invalid_camera_rows.push(index);
        }
    }
    let duplicate_camera_ids: Vec<_> = counts
        .iter()
        .filter_map(|(&id, &count)| (count > 1).then_some(id))
        .collect();

    use CameraReferenceStatus as Status;
    let mut references = Vec::new();
    for (entry, row) in optional_list(dialogue, "EntryList")?.iter().enumerate() {
        if !matches!(
            row.field("CameraAngle").map(|field| &field.value),
            Some(F::Dword(6))
        ) {
            continue;
        }
        let camera_id = camera_id(row);
        let status = match camera_id {
            Some(id) if id > 0 => match counts.get(&id) {
                Some(1) => Status::Found,
                Some(_) => Status::Ambiguous,
                None => Status::Missing,
            },
            _ => Status::InvalidId,
        };
        references.push(DialogueCameraReference {
            entry,
            camera_id,
            status,
        });
    }
    let valid = invalid_camera_rows.is_empty()
        && duplicate_camera_ids.is_empty()
        && references.iter().all(|r| matches!(r.status, Status::Found));
    Ok(DialogueCameraCheck {
        valid,
        references,
        invalid_camera_rows,
        duplicate_camera_ids,
    })
}

fn camera_id(row: &GffStruct) -> Option<i32> {
    match row.field("CameraID").map(|field| &field.value) {
        Some(F::Int(id)) => Some(*id),
        _ => None,
    }
}

fn optional_list<'a>(file: &'a GffFile, label: &str) -> Result<&'a [GffStruct]> {
    match file.root.field(label).map(|field| &field.value) {
        None => Ok(&[]),
        Some(F::List(rows)) => Ok(rows),
        Some(_) => Err(EditError::TypeMismatch {
            path: label.into(),
            message: "expected a native list".into(),
        }),
    }
}
