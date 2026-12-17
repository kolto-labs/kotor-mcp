//! Native Odyssey GIT placeable placement.
use crate::{EditError, Result};
use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};
use serde::Deserialize;
/// Common K1/K2 instance fields; per-instance K2 tweak colors are not authored.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placeable {
    pub template: String,
    pub position: [f32; 3],
    pub bearing: f32,
}
/// Append a placeable to an area GIT and return its zero-based index.
pub fn add_placeable(area: &mut GffFile, placement: &Placeable) -> Result<usize> {
    const LIST: &str = "Placeable List";
    if area.type_name().trim() != "GIT" {
        return Err(EditError::TypeMismatch {
            path: LIST.into(),
            message: "placeable placement requires an area GIT".into(),
        });
    }
    if placement.template.is_empty()
        || placement.template.len() > 16
        || !placement
            .template
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(EditError::InvalidValue {
            path: "TemplateResRef".into(),
            expected_type: "nonempty UTP resref of up to 16 ASCII letters, digits, or underscores"
                .into(),
        });
    }
    if !placement.bearing.is_finite() || !placement.position.iter().all(|v| v.is_finite()) {
        return Err(EditError::InvalidValue {
            path: LIST.into(),
            expected_type: "finite position and bearing".into(),
        });
    }
    let [x, y, z] = placement.position;
    let mut item = GffStruct::new();
    item.type_id = 9;
    for (name, value) in [
        (
            "TemplateResRef",
            F::ResRef(placement.template.clone().into()),
        ),
        ("X", F::Float(x)),
        ("Y", F::Float(y)),
        ("Z", F::Float(z)),
        ("Bearing", F::Float(placement.bearing)),
    ] {
        item.add_field(GffField::new(name, value));
    }
    let Some(field) = area.root.field_mut(LIST) else {
        area.root
            .add_field(GffField::new(LIST, F::List(vec![item])));
        return Ok(0);
    };
    let F::List(entries) = &mut field.value else {
        return Err(EditError::TypeMismatch {
            path: LIST.into(),
            message: "expected a placeable list".into(),
        });
    };
    let index = entries.len();
    entries.push(item);
    Ok(index)
}
