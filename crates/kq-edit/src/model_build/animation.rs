//! Strict flat ASCII input for the animation tracks the PC tile encoder can write.

use anyhow::{bail, ensure, Context, Result};
use kq_format::mdl::{controller_id, controller_name, NodeKind, Quat};
use odyssey_formats::mdl::{
    decode_packed_orientation, emitter_animation_columns, AnimationEvent, AnimationTrack,
    EmitterCurve, Keyframe, LightScalarProperty, PackedOrientationKey, TileLightTrack,
    TileNodeTrack,
};
use std::iter::Peekable;

type Line<'a> = (usize, Vec<&'a str>);

enum Curve<const N: usize, const B: usize> {
    Linear(Vec<Keyframe<N>>),
    Bezier(Vec<Keyframe<B>>),
}

const LIGHT_SCALAR_KEYS: [(LightScalarProperty, u32, &str, &str); 4] = [
    (LightScalarProperty::Radius, 88, "radius", "radiusbezier"),
    (
        LightScalarProperty::ShadowRadius,
        96,
        "shadowradius",
        "shadowradiusbezier",
    ),
    (
        LightScalarProperty::VerticalDisplacement,
        100,
        "verticaldisplacement",
        "verticaldisplacementbezier",
    ),
    (
        LightScalarProperty::Multiplier,
        140,
        "multiplier",
        "multiplierbezier",
    ),
];

enum ParticleCurve {
    Scalar(Curve<1, 3>),
    Color(Curve<3, 9>),
}

enum Orientations {
    Float(Vec<Keyframe<4>>),
    Packed(Vec<PackedOrientationKey>),
}

#[derive(Default)]
pub(super) struct Tracks {
    position: Option<Curve<3, 9>>,
    orientation: Option<Orientations>,
    scale: Option<Curve<1, 3>>,
    birth_rate: Option<Vec<Keyframe<1>>>,
    alpha: Option<Curve<1, 3>>,
    self_illumination: Option<Curve<3, 9>>,
    light_color: Option<Curve<3, 9>>,
    light_scalars: Vec<(LightScalarProperty, Curve<1, 3>)>,
    particles: Vec<(u32, ParticleCurve)>,
}

impl Tracks {
    pub(super) fn as_tracks(&self) -> Vec<TileNodeTrack<'_>> {
        [
            self.position.as_ref().map(|curve| {
                TileNodeTrack::Transform(match curve {
                    Curve::Linear(keys) => AnimationTrack::Position(keys),
                    Curve::Bezier(keys) => AnimationTrack::PositionBezier(keys),
                })
            }),
            self.orientation.as_ref().map(|keys| match keys {
                Orientations::Float(keys) => {
                    TileNodeTrack::Transform(AnimationTrack::Orientation(keys))
                }
                Orientations::Packed(keys) => TileNodeTrack::PackedOrientation(keys),
            }),
            self.scale.as_ref().map(|curve| {
                TileNodeTrack::Transform(match curve {
                    Curve::Linear(keys) => AnimationTrack::Scale(keys),
                    Curve::Bezier(keys) => AnimationTrack::ScaleBezier(keys),
                })
            }),
            self.birth_rate
                .as_deref()
                .map(TileNodeTrack::EmitterBirthRate),
            self.alpha.as_ref().map(|curve| match curve {
                Curve::Linear(keys) => TileNodeTrack::MeshAlpha(keys),
                Curve::Bezier(keys) => TileNodeTrack::MeshAlphaBezier(keys),
            }),
            self.self_illumination.as_ref().map(|curve| match curve {
                Curve::Linear(keys) => TileNodeTrack::MeshSelfIllumination(keys),
                Curve::Bezier(keys) => TileNodeTrack::MeshSelfIlluminationBezier(keys),
            }),
            self.light_color.as_ref().map(|curve| {
                TileNodeTrack::Light(match curve {
                    Curve::Linear(keys) => TileLightTrack::Color(keys),
                    Curve::Bezier(keys) => TileLightTrack::ColorBezier(keys),
                })
            }),
        ]
        .into_iter()
        .flatten()
        .chain(self.light_scalars.iter().map(|(property, curve)| {
            TileNodeTrack::Light(match curve {
                Curve::Linear(keys) => TileLightTrack::Scalar(*property, keys),
                Curve::Bezier(keys) => TileLightTrack::ScalarBezier(*property, keys),
            })
        }))
        .chain(
            self.particles
                .iter()
                .map(|(kind, curve)| TileNodeTrack::Emitter {
                    kind: *kind,
                    curve: match curve {
                        ParticleCurve::Scalar(Curve::Linear(keys)) => EmitterCurve::Scalar(keys),
                        ParticleCurve::Scalar(Curve::Bezier(keys)) => {
                            EmitterCurve::ScalarBezier(keys)
                        }
                        ParticleCurve::Color(Curve::Linear(keys)) => EmitterCurve::Color(keys),
                        ParticleCurve::Color(Curve::Bezier(keys)) => {
                            EmitterCurve::ColorBezier(keys)
                        }
                    },
                }),
        )
        .collect()
    }
}

pub(super) struct Clip {
    pub name: String,
    pub length: f32,
    pub transition_time: f32,
    pub nodes: Vec<(String, Tracks)>,
    events: Vec<(f32, String)>,
}

impl Clip {
    pub(super) fn events(&self) -> Vec<AnimationEvent<'_>> {
        self.events
            .iter()
            .map(|(time, name)| AnimationEvent { time: *time, name })
            .collect()
    }
}

pub(super) struct AnimationTarget<'a> {
    pub name: &'a str,
    pub parent: &'a str,
    pub kind: NodeKind,
    pub inline_render_mesh: bool,
}

pub(super) fn read_clip<'a>(
    lines: &mut Peekable<impl Iterator<Item = Line<'a>>>,
    label: &str,
    model: &str,
    geometry: &[AnimationTarget<'_>],
    implicit_parents: bool,
    compress_quaternions: bool,
) -> Result<Clip> {
    let mut length = None;
    let mut transition = None;
    let mut root = None;
    let mut nodes = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut events = Vec::new();
    while let Some((line, fields)) = lines.next() {
        let action = fields[0].to_ascii_lowercase();
        let args = &fields[1..];
        let mut read = || -> Result<bool> {
            match (action.as_str(), args) {
                ("length", [time]) if length.is_none() => length = Some(number(time)?),
                ("transtime", [time]) if transition.is_none() => transition = Some(number(time)?),
                ("animroot", [name]) if root.is_none() && name.eq_ignore_ascii_case(model) => {
                    root = Some(());
                }
                ("event", [time, name]) => events.push((number(time)?, (*name).into())),
                ("node", [kind, name]) if kind.eq_ignore_ascii_case("dummy") => {
                    let target = geometry
                        .iter()
                        .find(|target| name.eq_ignore_ascii_case(target.name))
                        .with_context(|| {
                            format!("animation node {name} is not an animatable tile node")
                        })?;
                    ensure!(seen.insert(target.name), "duplicate animation node {name}");
                    nodes.push((
                        target.name.to_owned(),
                        read_node(lines, target, implicit_parents, compress_quaternions)?,
                    ));
                }
                ("doneanim", [end_label, end_model])
                    if end_label.eq_ignore_ascii_case(label)
                        && end_model.eq_ignore_ascii_case(model) =>
                {
                    return Ok(true);
                }
                _ => bail!(
                    "unsupported animation directive or value: {}",
                    fields.join(" ")
                ),
            }
            Ok(false)
        };
        if read().with_context(|| format!("ASCII MDL line {line}"))? {
            return Ok(Clip {
                name: label.into(),
                length: length.context("animation needs a length directive")?,
                transition_time: transition.unwrap_or_default(),
                nodes,
                events,
            });
        }
    }
    bail!("animation {label} needs a matching doneanim")
}

fn read_node<'a>(
    lines: &mut Peekable<impl Iterator<Item = Line<'a>>>,
    target: &AnimationTarget<'_>,
    implicit_parent: bool,
    compress_quaternions: bool,
) -> Result<Tracks> {
    let mut tracks = Tracks::default();
    let mut parent_seen = false;
    while let Some((line, fields)) = lines.next() {
        let action = fields[0].to_ascii_lowercase();
        // PyKotor can print the light-node spelling for an ID reused by another node type.
        let action = match action.as_str() {
            "verticaldisplacementkey" if target.inline_render_mesh => "selfillumcolorkey",
            "verticaldisplacementbezierkey" if target.inline_render_mesh => {
                "selfillumcolorbezierkey"
            }
            action => action,
        };
        let args = &fields[1..];
        let mut read = || -> Result<bool> {
            if target.kind == NodeKind::Emitter {
                if let Some((kind, width, bezier)) = particle_key(action, implicit_parent) {
                    ensure!(
                        !tracks.particles.iter().any(|(parsed, _)| *parsed == kind),
                        "duplicate emitter track {action}"
                    );
                    let curve = match (width, bezier) {
                        (1, false) => ParticleCurve::Scalar(Curve::Linear(read_keys(
                            lines,
                            args,
                            key_values::<1>,
                        )?)),
                        (1, true) => ParticleCurve::Scalar(Curve::Bezier(read_keys(
                            lines,
                            args,
                            key_values::<3>,
                        )?)),
                        (3, false) => ParticleCurve::Color(Curve::Linear(read_keys(
                            lines,
                            args,
                            key_values::<3>,
                        )?)),
                        (3, true) => ParticleCurve::Color(Curve::Bezier(read_keys(
                            lines,
                            args,
                            key_values::<9>,
                        )?)),
                        _ => bail!("unsupported emitter controller width"),
                    };
                    tracks.particles.push((kind, curve));
                    return Ok(false);
                }
            }
            match (action, args) {
                ("parent", [name]) if !parent_seen && name.eq_ignore_ascii_case(target.parent) => {
                    parent_seen = true;
                }
                ("positionkey", count) if tracks.position.is_none() => {
                    tracks.position =
                        Some(Curve::Linear(read_keys(lines, count, key_values::<3>)?));
                }
                ("positionbezierkey", count) if tracks.position.is_none() => {
                    tracks.position =
                        Some(Curve::Bezier(read_keys(lines, count, key_values::<9>)?));
                }
                ("orientationkey", count) if tracks.orientation.is_none() => {
                    let keys = read_keys(lines, count, orientation_key)?;
                    tracks.orientation = Some(if compress_quaternions {
                        Orientations::Packed(
                            keys.into_iter()
                                .map(|key| {
                                    PackedOrientationKey::from_quaternion(key.time, key.value)
                                })
                                .collect::<std::io::Result<_>>()?,
                        )
                    } else {
                        Orientations::Float(keys)
                    });
                }
                ("orientationpackedkey", count) if tracks.orientation.is_none() => {
                    tracks.orientation =
                        Some(Orientations::Packed(read_keys(lines, count, |values| {
                            let [time, word] = values else {
                                bail!("packed orientation needs a time and one hexadecimal word");
                            };
                            let word = word
                                .strip_prefix("0x")
                                .context("packed orientation needs a 0x word")?;
                            Ok(PackedOrientationKey {
                                time: number(time)?,
                                word: u32::from_str_radix(word, 16)?,
                            })
                        })?));
                }
                ("scalekey", count) if tracks.scale.is_none() => {
                    tracks.scale = Some(Curve::Linear(read_keys(lines, count, key_values::<1>)?));
                }
                ("scalebezierkey", count) if tracks.scale.is_none() => {
                    tracks.scale = Some(Curve::Bezier(read_keys(lines, count, key_values::<3>)?));
                }
                ("birthratekey", count) if tracks.birth_rate.is_none() => {
                    tracks.birth_rate = Some(read_keys(lines, count, key_values::<1>)?);
                }
                ("alphakey", count) if tracks.alpha.is_none() => {
                    tracks.alpha = Some(Curve::Linear(read_keys(lines, count, key_values::<1>)?));
                }
                ("alphabezierkey", count) if tracks.alpha.is_none() => {
                    tracks.alpha = Some(Curve::Bezier(read_keys(lines, count, key_values::<3>)?));
                }
                ("selfillumcolorkey", count) if tracks.self_illumination.is_none() => {
                    tracks.self_illumination =
                        Some(Curve::Linear(read_keys(lines, count, key_values::<3>)?));
                }
                ("selfillumcolorbezierkey", count) if tracks.self_illumination.is_none() => {
                    tracks.self_illumination =
                        Some(Curve::Bezier(read_keys(lines, count, key_values::<9>)?));
                }
                ("colorkey", count) if tracks.light_color.is_none() => {
                    tracks.light_color =
                        Some(Curve::Linear(read_keys(lines, count, key_values::<3>)?));
                }
                ("colorbezierkey", count) if tracks.light_color.is_none() => {
                    tracks.light_color =
                        Some(Curve::Bezier(read_keys(lines, count, key_values::<9>)?));
                }
                // PyKotor omits the parent directive on a root animation node.
                ("endnode", [])
                    if parent_seen
                        || implicit_parent
                        || target.parent.eq_ignore_ascii_case("NULL") =>
                {
                    return Ok(true);
                }
                _ => {
                    let Some((property, bezier)) = light_scalar_key(action) else {
                        bail!(
                            "unsupported animation node directive or value: {}",
                            fields.join(" ")
                        );
                    };
                    ensure!(
                        !tracks
                            .light_scalars
                            .iter()
                            .any(|(parsed, _)| *parsed == property),
                        "duplicate light track {action}",
                    );
                    let curve = if bezier {
                        Curve::Bezier(read_keys(lines, args, key_values::<3>)?)
                    } else {
                        Curve::Linear(read_keys(lines, args, key_values::<1>)?)
                    };
                    tracks.light_scalars.push((property, curve));
                }
            }
            Ok(false)
        };
        if read().with_context(|| format!("ASCII MDL line {line}"))? {
            return Ok(tracks);
        }
    }
    bail!("animation node needs a parent and an endnode")
}

fn particle_key(action: &str, pykotor: bool) -> Option<(u32, usize, bool)> {
    let key = action.strip_suffix("key")?;
    let (name, bezier) = key
        .strip_suffix("bezier")
        .map_or((key, false), |name| (name, true));
    let kind = controller_id(NodeKind::Emitter, name).or_else(|| {
        // PyKotor writes these names when the animation node's wire type is dummy.
        if !pykotor {
            return None;
        }
        Some(match name {
            "radius" => 88,
            "bounceco" => 92,
            "shadowradius" => 96,
            "verticaldisplacement" => 100,
            "alpha" => 132,
            "multiplier" => 140,
            "randombirthrate" => 240,
            _ => return None,
        })
    })?;
    Some((kind, emitter_animation_columns(kind)?, bezier))
}

fn light_scalar_key(action: &str) -> Option<(LightScalarProperty, bool)> {
    let key = action.strip_suffix("key")?;
    LIGHT_SCALAR_KEYS
        .iter()
        .find_map(|&(property, _, linear, curve)| {
            if key == linear {
                Some((property, false))
            } else {
                (key == curve).then_some((property, true))
            }
        })
}

pub(super) fn read_keys<'a, Key>(
    lines: &mut Peekable<impl Iterator<Item = Line<'a>>>,
    count: &[&str],
    read_row: impl Fn(&[&str]) -> Result<Key>,
) -> Result<Vec<Key>> {
    let count: Option<u16> = match count {
        [] => None,
        [count] => Some(count.parse().context("invalid animation key count")?),
        _ => bail!("expected an optional animation key count"),
    };
    let mut keys = Vec::new();
    while count.is_none_or(|n| keys.len() < usize::from(n)) {
        let (line, fields) = lines.next().context("truncated animation key track")?;
        if count.is_none() && is_endlist(&fields) {
            break;
        }
        keys.push(
            read_row(&fields).with_context(|| format!("invalid animation key on line {line}"))?,
        );
    }
    if count.is_some() && lines.peek().is_some_and(|(_, fields)| is_endlist(fields)) {
        lines.next();
    }
    ensure!(!keys.is_empty(), "animation track needs at least one key");
    Ok(keys)
}

fn is_endlist(fields: &[&str]) -> bool {
    matches!(fields, [end] if end.eq_ignore_ascii_case("endlist"))
}

pub(super) fn key_values<const N: usize>(fields: &[&str]) -> Result<Keyframe<N>> {
    let (time, fields) = fields.split_first().context("missing animation key time")?;
    ensure!(fields.len() == N, "expected {N} animation key components");
    let mut values = [0.; N];
    for (value, field) in values.iter_mut().zip(fields) {
        *value = number(field)?;
    }
    Ok(Keyframe {
        time: number(time)?,
        value: values,
    })
}

pub(super) fn orientation_key(fields: &[&str]) -> Result<Keyframe<4>> {
    let Keyframe {
        time,
        value: [x, y, z, angle],
    } = key_values::<4>(fields)?;
    ensure!(
        angle == 0. || x != 0. || y != 0. || z != 0.,
        "nonzero orientation angle needs an axis"
    );
    let q = Quat::from_axis_angle([x, y, z], angle);
    Ok(Keyframe {
        time,
        value: [q.x, q.y, q.z, q.w],
    })
}

fn number(value: &str) -> Result<f32> {
    let value: f32 = value.parse()?;
    ensure!(value.is_finite(), "expected a finite animation value");
    Ok(value)
}

pub(super) fn project_clips(
    model: &kq_format::mdl::Model,
    geometry: &[kq_format::mdl::Node],
    packed: &kq_format::mdl::PackedAnimationOrientations,
) -> Result<String> {
    use std::fmt::Write;
    let geometry: std::collections::HashMap<_, _> =
        super::hierarchy::ordered_nodes(&model.name, geometry)
            .into_iter()
            .filter(|(_, node)| node.kind != kq_format::mdl::NodeKind::Aabb)
            .map(|(parent, node)| (node.name.as_str(), (parent, node.kind)))
            .collect();
    let mut text = String::new();
    for (index, clip) in model.animations.iter().enumerate() {
        ensure!(
            clip.root_model == model.name,
            "tile animation root must match the model"
        );
        let [root] = clip.nodes.as_slice() else {
            bail!("tile animation needs one dummy root");
        };
        ensure!(root.name == model.name, "unexpected animation root name");
        writeln!(text, "newanim {} {}", clip.name, model.name)?;
        writeln!(text, "  length {}", clip.length)?;
        writeln!(text, "  transtime {}", clip.transtime)?;
        writeln!(text, "  animroot {}", clip.root_model)?;
        for event in &clip.events {
            writeln!(text, "  event {} {}", event.time, event.name)?;
        }
        let words =
            |node: &kq_format::mdl::Node| packed.get(&(index, node.node_id)).map(Vec::as_slice);
        project_node(&mut text, root, "NULL", NodeKind::Dummy, words(root))?;
        let mut pending: Vec<_> = root
            .children
            .iter()
            .rev()
            .map(|child| (model.name.as_str(), child))
            .collect();
        while let Some((parent, child)) = pending.pop() {
            let Some(&(geometry_parent, target_kind)) = geometry.get(child.name.as_str()) else {
                bail!("tile animation node must match its geometry name");
            };
            ensure!(
                geometry_parent == parent,
                "tile animation node must match its geometry parent"
            );
            project_node(&mut text, child, parent, target_kind, words(child))?;
            pending.extend(
                child
                    .children
                    .iter()
                    .rev()
                    .map(|nested| (child.name.as_str(), nested)),
            );
        }
        writeln!(text, "doneanim {} {}", clip.name, model.name)?;
    }
    Ok(text)
}

fn document_packed_keys(
    controller: &kq_format::mdl::Controller,
) -> Result<Option<Vec<PackedOrientationKey>>> {
    if controller.packed_orientation_words.is_empty() {
        return Ok(None);
    }
    ensure!(
        controller.controller_type == 20
            && !controller.bezier
            && controller.packed_orientation_words.len() == controller.rows.len(),
        "packed rotation words require one word per linear orientation key"
    );
    let keys = controller
        .rows
        .iter()
        .zip(&controller.packed_orientation_words)
        .map(|(row, &word)| {
            let rotation: [f32; 4] = row
                .data
                .as_slice()
                .try_into()
                .context("packed orientation needs an XYZW quaternion")?;
            if rotation.map(f32::to_bits) == decode_packed_orientation(word).map(f32::to_bits) {
                Ok(PackedOrientationKey {
                    time: row.time,
                    word,
                })
            } else {
                Ok(PackedOrientationKey::from_quaternion(row.time, rotation)?)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(keys))
}

fn project_node(
    text: &mut String,
    node: &kq_format::mdl::Node,
    parent: &str,
    target_kind: NodeKind,
    packed: Option<&[PackedOrientationKey]>,
) -> Result<()> {
    use std::fmt::Write;
    ensure!(
        node.kind == NodeKind::Dummy,
        "animation node must be a dummy"
    );
    writeln!(text, "  node dummy {}", node.name)?;
    writeln!(text, "    parent {parent}")?;
    for controller in &node.controllers {
        let document_keys = document_packed_keys(controller)?;
        if let (20, Some(keys)) = (
            controller.controller_type,
            packed.or(document_keys.as_deref()),
        ) {
            ensure!(
                keys.len() == controller.rows.len(),
                "invalid packed orientation rows"
            );
            writeln!(text, "    orientationpackedkey")?;
            for key in keys {
                writeln!(text, "      {} 0x{:08x}", key.time, key.word)?;
            }
            writeln!(text, "    endlist")?;
            continue;
        }
        let kind = controller.controller_type;
        let bezier = controller.bezier;
        let (name, width) = if let Some(width) =
            emitter_animation_columns(kind).filter(|_| target_kind == NodeKind::Emitter)
        {
            let mut name = controller_name(0x4, kind);
            if bezier {
                name.push_str("bezier");
            }
            (
                std::borrow::Cow::Owned(name),
                if bezier { width * 3 } else { width },
            )
        } else {
            let (name, width) = match (kind, bezier, target_kind) {
                (8, false, _) => ("position", 3),
                (8, true, _) => ("positionbezier", 9),
                (20, false, _) => ("orientation", 4),
                (36, false, _) => ("scale", 1),
                (36, true, _) => ("scalebezier", 3),
                (100, false, NodeKind::Trimesh | NodeKind::Danglymesh | NodeKind::Skin) => {
                    ("selfillumcolor", 3)
                }
                (100, true, NodeKind::Trimesh | NodeKind::Danglymesh | NodeKind::Skin) => {
                    ("selfillumcolorbezier", 9)
                }
                (132, false, NodeKind::Trimesh | NodeKind::Danglymesh | NodeKind::Skin) => {
                    ("alpha", 1)
                }
                (132, true, NodeKind::Trimesh | NodeKind::Danglymesh | NodeKind::Skin) => {
                    ("alphabezier", 3)
                }
                (76, false, NodeKind::Light) => ("color", 3),
                (76, true, NodeKind::Light) => ("colorbezier", 9),
                (_, _, NodeKind::Light) => {
                    let (_, _, linear, curve) = LIGHT_SCALAR_KEYS
                        .iter()
                        .find(|(_, id, _, _)| *id == kind)
                        .with_context(|| {
                            format!("unsupported light animation controller {kind}")
                        })?;
                    if bezier {
                        (*curve, 3)
                    } else {
                        (*linear, 1)
                    }
                }
                _ => bail!("unsupported tile animation controller {kind} or interpolation mode"),
            };
            (std::borrow::Cow::Borrowed(name), width)
        };
        writeln!(text, "    {name}key")?;
        for row in &controller.rows {
            write!(text, "      {}", row.time)?;
            match (name.as_ref(), row.data.as_slice()) {
                ("orientation", [x, y, z, w]) => {
                    let length = x.hypot(*y).hypot(*z);
                    if length == 0. {
                        write!(text, " 0 0 1 0")?;
                    } else {
                        let angle = 2. * length.atan2(*w);
                        write!(
                            text,
                            " {} {} {} {angle}",
                            x / length,
                            y / length,
                            z / length
                        )?;
                    }
                }
                ("orientation", _) => bail!("invalid width for {name} animation key"),
                (_, values) if values.len() == width => {
                    for value in values {
                        write!(text, " {value}")?;
                    }
                }
                _ => bail!("invalid width for {name} animation key"),
            }
            writeln!(text)?;
        }
        writeln!(text, "    endlist")?;
    }
    writeln!(text, "  endnode")?;
    Ok(())
}
