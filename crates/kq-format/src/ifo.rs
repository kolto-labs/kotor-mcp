//! Module entry point relationships in an Odyssey IFO.

use odyssey_formats::gff::{FieldValue, GffFile};

/// ResRef used to load the module's initial ARE and GIT resources.
pub fn entry_area(ifo: &GffFile) -> Option<&str> {
    match &ifo.root.field("Mod_Entry_Area")?.value {
        FieldValue::ResRef(area) if !area.is_empty() => Some(area),
        _ => None,
    }
}
