//! Names-only projection and original fixtures for standalone camera models.
use kq_format::mdl::{self, NodeKind};
use odyssey_formats::mdl::{
    encode_animated_tile_hierarchy, AnimationTrack, Edition, Keyframe, ModelClassification,
    TileAnimationNode, TileGroup, TileHierarchy, TileHierarchyAnimation, TileNodeTrack,
};
use std::collections::BTreeSet;
use std::path::Path;

use super::Game;
use crate::Result;

const HOOK: &str = "camerahook";

pub(super) fn valid_clips(clips: &[String]) -> bool {
    let mut seen = BTreeSet::new();
    (1..=1024).contains(&clips.len())
        && clips.iter().all(|name| {
            (1..=31).contains(&name.len())
                && name.bytes().all(|byte| byte.is_ascii_graphic())
                && seen.insert(name.to_ascii_lowercase())
        })
}

pub(super) fn capture(data: &[u8], path: &Path, resref: &str) -> Option<Vec<String>> {
    let (mdx_size, _) = mdl::read_binary_dependencies(data, path).ok()?;
    if mdx_size != 0 {
        return None;
    }
    let model = mdl::read(data, path).ok()?;
    let root = model.root.as_deref()?;
    let [hook] = root.children.as_slice() else {
        return None;
    };
    if !model.classification.eq_ignore_ascii_case("character")
        || !model.supermodel.eq_ignore_ascii_case("NULL")
        || !model.name.eq_ignore_ascii_case(resref)
        || !root.name.eq_ignore_ascii_case(resref)
        || root.kind != NodeKind::Dummy
        || hook.kind != NodeKind::Dummy
        || !hook.name.eq_ignore_ascii_case(HOOK)
        || !hook.children.is_empty()
        || !model.warnings.is_empty()
    {
        return None;
    }
    let names: Vec<_> = model.animations.into_iter().map(|clip| clip.name).collect();
    valid_clips(&names).then_some(names)
}

pub(super) fn fixture(game: Game, name: &str, clips: &[String]) -> Result<Vec<u8>> {
    let edition = match game {
        Game::K1 => Edition::K1,
        Game::K2 => Edition::K2,
    };
    let origin = [0., -2., 1.5];
    let orientation = [0., 0., 0., 1.];
    let group = [TileGroup {
        name: HOOK,
        parent: name,
        position: origin,
        orientation,
    }];
    let positions = [
        Keyframe {
            time: 0.,
            value: origin,
        },
        Keyframe {
            time: 1.,
            value: [0., -1., 1.5],
        },
    ];
    let tracks = [TileNodeTrack::Transform(AnimationTrack::Position(
        &positions,
    ))];
    let nodes = [TileAnimationNode {
        node_name: HOOK,
        tracks: &tracks,
    }];
    let clips: Vec<_> = clips
        .iter()
        .map(|name| TileHierarchyAnimation {
            name,
            length: 1.,
            transition_time: 0.,
            events: &[],
            nodes: &nodes,
        })
        .collect();
    let pair = encode_animated_tile_hierarchy(
        edition,
        name,
        &[],
        None,
        &[],
        &[],
        TileHierarchy {
            groups: &group,
            attachments: &[],
        },
        &clips,
    )?
    .with_classification(ModelClassification::Character, 0)?;
    if !pair.mdx.is_empty() {
        return Err(crate::EditError::Format(
            "standalone camera unexpectedly uses an MDX buffer".into(),
        ));
    }
    Ok(pair.mdl)
}
