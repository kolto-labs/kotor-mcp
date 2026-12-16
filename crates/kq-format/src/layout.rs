//! Cross-resource room references in Odyssey layouts.
pub use odyssey_formats::{lyt::LytFile, vis::VisFile};
use serde::Serialize;
use std::collections::HashSet;

#[derive(Debug, Serialize)]
pub struct MissingRoom {
    pub reference: &'static str,
    pub owner: String,
    pub room: String,
}

#[derive(Debug, Serialize)]
pub struct LayoutCheck {
    pub rooms: usize,
    pub missing: usize,
    pub diagnostics: Vec<MissingRoom>,
}

/// Check every reference, retaining at most 100 examples in deterministic traversal order.
pub fn check(layout: &LytFile, visibility: &VisFile) -> LayoutCheck {
    let rooms: HashSet<_> = layout
        .rooms
        .iter()
        .map(|r| r.model.to_ascii_lowercase())
        .collect();
    let mut report = LayoutCheck {
        rooms: layout.rooms.len(),
        missing: 0,
        diagnostics: Vec::new(),
    };
    let mut check_room = |reference, owner: &str, room: &str| {
        if !rooms.contains(&room.to_ascii_lowercase()) {
            report.missing += 1;
            if report.diagnostics.len() < 100 {
                report.diagnostics.push(MissingRoom {
                    reference,
                    owner: owner.chars().take(128).collect(),
                    room: room.chars().take(128).collect(),
                });
            }
        }
    };
    for (observer, targets) in &visibility.rooms {
        check_room("vis_observer", observer, observer);
        for target in targets {
            check_room("vis_target", observer, target);
        }
    }
    for hook in &layout.door_hooks {
        check_room("lyt_door_hook", &hook.door, &hook.room);
    }
    report
}
