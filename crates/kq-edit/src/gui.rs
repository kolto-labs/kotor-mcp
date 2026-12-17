//! Resolution changes for Odyssey GUI layouts.

use anyhow::{bail, ensure, Context, Result};
use odyssey_formats::gff::{FieldValue, GffFile, GffStruct};

/// Resize the panel and its controls while retaining the rest of the GFF tree.
pub fn resize(mut gui: GffFile, size: [i32; 2]) -> Result<(GffFile, [i32; 2])> {
    ensure!(
        gui.file_type == *b"GUI ",
        "expected an Odyssey GUI resource"
    );
    let extent = extent(&mut gui.root)?;
    let source = [*integer(extent, "WIDTH")?, *integer(extent, "HEIGHT")?];
    ensure!(
        source
            .into_iter()
            .chain(size)
            .all(|dimension| dimension > 0),
        "GUI dimensions must be positive"
    );
    *integer(extent, "WIDTH")? = size[0];
    *integer(extent, "HEIGHT")? = size[1];
    resize_children(&mut gui.root, source, size)?;
    Ok((gui, source))
}

fn resize_children(node: &mut GffStruct, source: [i32; 2], size: [i32; 2]) -> Result<()> {
    if let Some(field) = node.field_mut("CONTROLS") {
        let FieldValue::List(controls) = &mut field.value else {
            bail!("GUI CONTROLS must be a GFF list");
        };
        for (index, control) in controls.iter_mut().enumerate() {
            resize_control(control, source, size)
                .with_context(|| format!("GUI CONTROLS[{index}]"))?;
        }
    }
    for label in ["SCROLLBAR", "PROTOITEM"] {
        if let Some(field) = node.field_mut(label) {
            let FieldValue::Struct(control) = &mut field.value else {
                bail!("GUI {label} must be a GFF struct");
            };
            resize_control(control, source, size).with_context(|| format!("GUI {label}"))?;
        }
    }
    Ok(())
}

fn resize_control(control: &mut GffStruct, source: [i32; 2], size: [i32; 2]) -> Result<()> {
    let extent = extent(control)?;
    for (label, axis) in [("LEFT", 0), ("TOP", 1), ("WIDTH", 0), ("HEIGHT", 1)] {
        let value = integer(extent, label)?;
        let scaled = i64::from(*value) * i64::from(size[axis]) / i64::from(source[axis]);
        *value =
            i32::try_from(scaled).with_context(|| format!("scaled GUI {label} exceeds i32"))?;
    }
    resize_children(control, source, size)
}

fn extent(node: &mut GffStruct) -> Result<&mut GffStruct> {
    match node.field_mut("EXTENT").map(|field| &mut field.value) {
        Some(FieldValue::Struct(extent)) => Ok(extent),
        _ => bail!("GUI node requires an EXTENT struct"),
    }
}

fn integer<'a>(extent: &'a mut GffStruct, label: &str) -> Result<&'a mut i32> {
    match extent.field_mut(label).map(|field| &mut field.value) {
        Some(FieldValue::Int(value)) => Ok(value),
        _ => bail!("GUI EXTENT requires signed i32 {label}"),
    }
}
