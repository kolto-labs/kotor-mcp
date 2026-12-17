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

/// The collision audit keeps the LYT order because WOK transitions use room indices.
#[derive(Debug, Serialize)]
pub struct WalkmeshCheck {
    pub room_order: Vec<String>,
    pub rooms_without_walkmesh: Vec<usize>,
    pub transitions: Vec<RoomTransition>,
    pub invalid_transitions: usize,
    pub unpaired_transitions: usize,
}

#[derive(Debug, Serialize)]
pub struct RoomTransition {
    pub room: usize,
    pub edge: usize,
    pub target: u32,
    pub problem: Option<&'static str>,
    pub matching_reverse: bool,
}

/// Inspect the outbound WOK edges, preserving intentional one-way links in the report.
/// Values in `walkmeshes` use the same room order as the LYT.
pub fn check_walkmeshes(layout: &LytFile, walkmeshes: &[Option<crate::bwm::Bwm>]) -> WalkmeshCheck {
    use std::collections::BTreeMap;

    let mut report = WalkmeshCheck {
        room_order: layout.rooms.iter().map(|room| room.model.clone()).collect(),
        rooms_without_walkmesh: Vec::new(),
        transitions: Vec::new(),
        invalid_transitions: 0,
        unpaired_transitions: 0,
    };
    let mut edges = BTreeMap::<(usize, u32), Vec<[crate::bwm::Vec3; 2]>>::new();
    let mut pairs = Vec::new();

    for (room, _) in layout.rooms.iter().enumerate() {
        let Some(mesh) = walkmeshes.get(room).and_then(Option::as_ref) else {
            report.rooms_without_walkmesh.push(room);
            continue;
        };
        for (face_index, face) in mesh.faces.iter().enumerate() {
            for (side, target) in face.transitions.iter().copied().enumerate() {
                let Some(target) = target else { continue };
                let pair = mesh
                    .vertices
                    .get(face.vertices[side] as usize)
                    .zip(mesh.vertices.get(face.vertices[(side + 1) % 3] as usize))
                    .map(|(&start, &end)| [start, end]);
                let problem = if target as usize >= layout.rooms.len() {
                    Some("target room index is outside the layout")
                } else if target as usize == room {
                    Some("transition targets its own room")
                } else if walkmeshes
                    .get(target as usize)
                    .and_then(Option::as_ref)
                    .is_none()
                {
                    Some("target room has no walkmesh")
                } else if !pair.is_some_and(|pair| pair.into_iter().all(finite)) {
                    Some("transition edge has invalid vertices")
                } else {
                    None
                };

                let valid_pair = pair.filter(|_| problem.is_none());
                if let Some(pair) = valid_pair {
                    edges.entry((room, target)).or_default().push(pair);
                } else {
                    report.invalid_transitions += 1;
                }
                pairs.push(valid_pair);
                report.transitions.push(RoomTransition {
                    room,
                    edge: face_index * 3 + side,
                    target,
                    problem,
                    matching_reverse: false,
                });
            }
        }
    }

    for (edge, pair) in report.transitions.iter_mut().zip(pairs) {
        let Some([start, end]) = pair else { continue };
        edge.matching_reverse = edges
            .get(&(edge.target as usize, edge.room as u32))
            .is_some_and(|candidates| {
                candidates
                    .iter()
                    .any(|&[back_start, back_end]| near(start, back_end) && near(end, back_start))
            });
        if !edge.matching_reverse {
            report.unpaired_transitions += 1;
        }
    }
    report
}

fn finite(point: crate::bwm::Vec3) -> bool {
    [point.x, point.y, point.z].into_iter().all(f32::is_finite)
}

fn near(a: crate::bwm::Vec3, b: crate::bwm::Vec3) -> bool {
    // The Odyssey room linker pairs opposite edges whose endpoints each
    // have squared distance below 0.01 in baked world coordinates.
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    let dz = a.z - b.z;
    dx * dx + dy * dy + dz * dz < 0.01
}
