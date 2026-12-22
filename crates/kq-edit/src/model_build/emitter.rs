//! Static emitter interchange for the flat and PyKotor ASCII dialects.

use std::{collections::HashSet, fmt::Write};

use anyhow::{bail, ensure, Context, Result};
use kq_format::mdl::{controller_id, controller_name, Node, NodeKind, Property, Quat};
use odyssey_formats::mdl::{StaticEmitterController, StaticTileEmitter};

use super::ascii::numbers;

const STRINGS: [(&str, &str); 6] = [
    ("update", "update"),
    ("render", "render"),
    ("blend", "blend"),
    ("texture", "texture"),
    ("chunkname", "chunkname"),
    ("m_sDepthTextureName", "depth_texture"),
];

const FLAGS: [&str; 13] = [
    "p2p",
    "p2p_sel",
    "affectedByWind",
    "m_isTinted",
    "bounce",
    "random",
    "inherit",
    "inheritvel",
    "inherit_local",
    "splat",
    "inherit_part",
    "depth_texture",
    "emitterflag13",
];

#[derive(Default)]
pub(super) struct EmitterSource {
    pub(super) name: String,
    strings: [String; 6],
    header: StaticTileEmitter<'static>,
    controllers: Vec<(u32, Vec<f32>)>,
}

impl EmitterSource {
    pub fn controller_rows(&self) -> Vec<StaticEmitterController<'_>> {
        self.controllers
            .iter()
            .map(|(kind, values)| StaticEmitterController {
                kind: *kind,
                values,
            })
            .collect()
    }

    pub fn as_emitter<'a>(
        &'a self,
        controllers: &'a [StaticEmitterController<'a>],
    ) -> StaticTileEmitter<'a> {
        let [update, render, blend, texture, chunk_name, depth_texture_name] = &self.strings;
        StaticTileEmitter {
            node_name: &self.name,
            update,
            render,
            blend,
            texture,
            chunk_name,
            depth_texture_name,
            controllers,
            ..self.header
        }
    }

    fn push_controller(&mut self, kind: u32, values: Vec<f32>) -> Result<()> {
        ensure!(
            !self.controllers.iter().any(|(id, _)| *id == kind),
            "duplicate emitter controller {kind}"
        );
        self.controllers.push((kind, values));
        Ok(())
    }
}

fn value<'a>(values: &[&'a str]) -> Result<&'a str> {
    let [single] = values else {
        bail!("expected one emitter value")
    };
    Ok(*single)
}

// Earlier parsers expose native 32-bit fields as signed values. Accept either
// spelling without changing the original word.
fn word(values: &[&str]) -> Result<u32> {
    let text = value(values)?;
    if text.starts_with('-') {
        return Ok(text.parse::<i32>()? as u32);
    }
    Ok(text.parse()?)
}

fn controller_values(kind: u32, values: &[&str], axis_angle: bool) -> Result<Vec<f32>> {
    Ok(match kind {
        8 | 284 | 380 | 392 => numbers::<3>(values)?.to_vec(),
        20 => {
            let [x, y, z, w] = numbers::<4>(values)?;
            if axis_angle {
                let q = Quat::from_axis_angle([x, y, z], w);
                vec![q.x, q.y, q.z, q.w]
            } else {
                vec![x, y, z, w]
            }
        }
        _ => numbers::<1>(values)?.to_vec(),
    })
}

pub(super) fn read<'a>(
    name: &str,
    lines: &mut impl Iterator<Item = (usize, Vec<&'a str>)>,
) -> Result<(String, EmitterSource)> {
    let mut emitter = EmitterSource {
        name: name.into(),
        ..Default::default()
    };
    let mut braced = false;
    let mut parent = None;
    let mut seen = HashSet::new();
    let mut rest = [None, None];
    let mut named_flags = false;
    while let Some((line, fields)) = lines.next() {
        let result = (|| -> Result<bool> {
            let values = &fields[1..];
            let mut key = fields[0].to_ascii_lowercase();
            // The ASCII flag uses 0 or 1. Older source also uses this
            // spelling as an alias for the depth texture resource name.
            if key == "depth_texture" && !matches!(values, ["0" | "1"]) {
                key = "m_sdepthtexturename".to_owned();
            }
            ensure!(
                seen.insert(key.clone()),
                "duplicate emitter directive {key}"
            );
            if let Some(index) = STRINGS
                .iter()
                .position(|(label, _)| label.eq_ignore_ascii_case(&key))
            {
                emitter.strings[index] = if values.is_empty() {
                    String::new()
                } else {
                    value(values)?.into()
                };
                return Ok(false);
            }
            if let Some(bit) = FLAGS
                .iter()
                .position(|flag| flag.eq_ignore_ascii_case(&key))
                .or_else(|| (key == "randomorder").then_some(12))
            {
                ensure!(
                    !seen.contains("emitterflags"),
                    "use either named emitter flags or emitterflags"
                );
                ensure!(
                    !(seen.contains("randomorder") && seen.contains("emitterflag13")),
                    "duplicate random order flag"
                );
                named_flags = true;
                match values {
                    ["0"] => {}
                    ["1"] => emitter.header.flags |= 1 << bit,
                    _ => bail!("emitter flags must be 0 or 1"),
                }
                return Ok(false);
            }
            match (key.as_str(), values) {
                ("{", []) if seen.len() == 1 => braced = true,
                ("parent", [value]) => parent = Some((*value).to_owned()),
                ("endnode" | "}", []) if (key == "}") == braced => return Ok(true),
                ("deadspace", values) => emitter.header.dead_space = numbers::<1>(values)?[0],
                ("blastradius", values) => emitter.header.blast_radius = numbers::<1>(values)?[0],
                ("blastlength", values) => emitter.header.blast_length = numbers::<1>(values)?[0],
                ("numbranches", values) => emitter.header.branch_count = word(values)?,
                ("controlptsmoothing", values) => {
                    emitter.header.control_point_smoothing = word(values)?
                }
                ("xgrid", values) => emitter.header.x_grid = word(values)?,
                ("ygrid", values) => emitter.header.y_grid = word(values)?,
                ("spawntype", values) => emitter.header.spawn_type = word(values)?,
                ("twosidedtex", values) => emitter.header.two_sided_texture = word(values)?,
                ("loop", values) => emitter.header.loop_value = word(values)?,
                ("renderorder", values) => emitter.header.render_order = value(values)?.parse()?,
                ("m_bframeblending", values) => {
                    emitter.header.frame_blending = value(values)?.parse()?
                }
                ("emitterreserved", values) => {
                    emitter.header.reserved_byte = value(values)?.parse()?
                }
                ("emitterflags", values) => {
                    ensure!(
                        !named_flags,
                        "use either named emitter flags or emitterflags"
                    );
                    emitter.header.flags = word(values)?;
                }
                ("position", values) if braced => {
                    rest[0] = Some(controller_values(8, values, false)?)
                }
                ("orientation", values) if braced => {
                    rest[1] = Some(controller_values(20, values, false)?)
                }
                (key, values) if key.ends_with("key") => {
                    let label = key.strip_suffix("key").unwrap();
                    let kind = controller_id(NodeKind::Emitter, label).with_context(|| {
                        format!("unsupported static emitter controller {label}")
                    })?;
                    let (_, row) = lines.next().context("missing emitter controller row")?;
                    let [time, data @ ..] = row.as_slice() else {
                        bail!("missing emitter controller time")
                    };
                    ensure!(
                        time.parse::<f32>()? == 0.,
                        "static emitter controller must use time zero"
                    );
                    match values {
                        ["1"] => {}
                        [] => {
                            let (_, end) =
                                lines.next().context("unterminated emitter controller")?;
                            ensure!(
                                end.len() == 1 && end[0].eq_ignore_ascii_case("endlist"),
                                "expected exactly one static emitter controller row"
                            );
                        }
                        _ => bail!("expected exactly one static emitter controller row"),
                    }
                    emitter.push_controller(kind, controller_values(kind, data, kind == 20)?)?;
                }
                ("orientationquat", values) => {
                    emitter.push_controller(20, controller_values(20, values, false)?)?;
                }
                (key, values) => {
                    let kind = controller_id(NodeKind::Emitter, key)
                        .with_context(|| format!("unsupported emitter directive {key}"))?;
                    emitter.push_controller(kind, controller_values(kind, values, kind == 20)?)?;
                }
            }
            Ok(false)
        })();
        if result.with_context(|| format!("ASCII MDL line {line}"))? {
            // PyKotor writes rest transforms before the controller lists.
            // The time-zero rows are more precise than its rounded rest fields.
            for (index, (kind, default, values)) in [
                (8, &[0., 0., 0.][..], rest[0].take()),
                (20, &[0., 0., 0., 1.][..], rest[1].take()),
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(values) = values {
                    if values != default && !emitter.controllers.iter().any(|(id, _)| *id == kind) {
                        emitter
                            .controllers
                            .insert(index.min(emitter.controllers.len()), (kind, values));
                    }
                }
            }
            return Ok((parent.context("emitter needs a parent")?, emitter));
        }
    }
    bail!("unterminated emitter node")
}

pub(super) fn write(out: &mut String, root: &str, node: &Node, pykotor: bool) -> Result<()> {
    let emitter = node.emitter.as_ref().context("emitter node has no data")?;
    let fields = &emitter.fields;
    writeln!(out, "node emitter {}\n  parent {root}", node.name)?;
    for (label, property) in [
        ("deadspace", "deadSpace"),
        ("blastRadius", "blastRadius"),
        ("blastLength", "blastLength"),
        ("numBranches", "numBranches"),
        ("controlptsmoothing", "controlptsmoothing"),
        ("xgrid", "xgrid"),
        ("ygrid", "ygrid"),
        ("spawntype", "spawntype"),
        ("twosidedtex", "twosidedtex"),
        ("loop", "loop"),
        ("renderorder", "renderorder"),
        ("m_bFrameBlending", "frameBlending"),
    ]
    .into_iter()
    .chain(STRINGS)
    {
        match fields.get(property) {
            Some(Property::Number(n)) => writeln!(out, "  {label} {n}")?,
            Some(Property::Text(s)) => writeln!(out, "  {label} {s}")?,
            _ => {}
        }
    }
    if emitter.reserved_byte != 0 {
        writeln!(out, "  emitterreserved {}", emitter.reserved_byte)?;
    }
    if let Some(Property::Number(flags)) = fields.get("flags") {
        let flags = (*flags as i32) as u32;
        if flags >> FLAGS.len() != 0 {
            writeln!(out, "  emitterflags {flags}")?;
        } else {
            for (index, flag) in FLAGS.iter().enumerate() {
                if flags & (1 << index) != 0 {
                    writeln!(out, "  {flag} 1")?;
                }
            }
        }
    }
    for controller in &node.controllers {
        let [row] = controller.rows.as_slice() else {
            bail!("emitter export requires static controllers")
        };
        ensure!(
            row.time == 0. && !controller.bezier,
            "emitter export requires static controllers"
        );
        if controller.controller_type == 20 {
            let [x, y, z, w] = row.data.as_slice() else {
                bail!("invalid emitter orientation width")
            };
            if let Some([x, y, z, angle]) = super::ascii::exact_axis_angle([*x, *y, *z, *w]) {
                if pykotor {
                    writeln!(
                        out,
                        "  orientationkey\n    0 {x} {y} {z} {angle}\n  endlist"
                    )?;
                } else {
                    writeln!(out, "  orientation {x} {y} {z} {angle}")?;
                }
            } else {
                ensure!(!pykotor, "use mdl-ascii for an exact emitter quaternion");
                writeln!(out, "  orientationquat {x} {y} {z} {w}")?;
            }
            continue;
        }
        let label = controller_name(5, controller.controller_type);
        // PyKotor interprets scalar position as a rest transform, not a controller.
        let position_key = pykotor && controller.controller_type == 8;
        if position_key {
            write!(out, "  {label}key\n    0")?;
        } else {
            write!(out, "  {label}")?;
        }
        for value in &row.data {
            write!(out, " {value}")?;
        }
        writeln!(out)?;
        if position_key {
            writeln!(out, "  endlist")?;
        }
    }
    writeln!(out, "endnode")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{ascii, encode_tile};
    use kq_index::Game;

    #[test]
    fn emitter_depth_flag_and_texture_name_are_independent() {
        let source = "newmodel fx\nbeginmodelgeom fx\nnode dummy fx\nparent NULL\nendnode\n\
                      node emitter particles\n{\nparent fx\nm_sDepthTextureName depth\n\
                      depth_texture 1\n}\nendmodelgeom fx\ndonemodel fx\n";
        for (flag, bits) in [("0", 0), ("1", 1 << 11)] {
            let input = source.replace("depth_texture 1", &format!("depth_texture {flag}"));
            let parsed = ascii::parse_tile(&input).unwrap();
            let emitter = parsed.emitters[0].as_emitter(&[]);
            assert_eq!(emitter.depth_texture_name, "depth");
            assert_eq!(emitter.flags, bits);
        }
        let legacy = source.replace(
            "m_sDepthTextureName depth\ndepth_texture 1",
            "depth_texture depth",
        );
        let parsed = ascii::parse_tile(&legacy).unwrap();
        assert_eq!(
            parsed.emitters[0].as_emitter(&[]).depth_texture_name,
            "depth"
        );
        let duplicate = source.replace("depth_texture 1", "depth_texture 1\ndepth_texture 0");
        assert!(ascii::parse_tile(&duplicate).is_err());
    }

    #[test]
    fn emitter_ascii_round_trip_retains_reserved_data_and_static_orientation() {
        let text = "newmodel fx
setsupermodel fx NULL
classification Tile
beginmodelgeom fx
node dummy fx
  parent NULL
endnode
node emitter particles
  parent fx
  position 1.25 2.5 3.75
  orientationquat 0 0 0.6 0.8
  birthrate 13
  m_sDepthTextureName depth
  emitterflags 2147485696
  emitterreserved 63
endnode
endmodelgeom fx
donemodel fx
";
        for game in [Game::K1, Game::K2] {
            let tile = ascii::parse_tile(text).unwrap();
            let first = encode_tile(game, &tile).unwrap();
            let exported = ascii::export(
                &first.mdl,
                &first.mdx,
                std::path::Path::new("fx.mdl"),
                true,
                false,
            )
            .unwrap();
            assert!(exported.contains("emitterflags 2147485696"));
            assert!(exported.contains("emitterreserved 63"));
            let second = encode_tile(game, &ascii::parse_tile(&exported).unwrap()).unwrap();
            assert_eq!((first.mdl, first.mdx), (second.mdl, second.mdx));
            let standard = text.replace("orientationquat 0 0 0.6 0.8", "orientation 0 0 0 0");
            let tile = ascii::parse_tile(&standard).unwrap();
            let first = encode_tile(game, &tile).unwrap();
            let exported = ascii::export(
                &first.mdl,
                &first.mdx,
                std::path::Path::new("fx.mdl"),
                true,
                true,
            )
            .unwrap();
            assert!(exported.contains("positionkey\n    0 1.25 2.5 3.75"));
            assert!(exported.contains("orientationkey\n    0 0 0 0 0"));
            let rebuilt = encode_tile(game, &ascii::parse_tile(&exported).unwrap()).unwrap();
            assert_eq!((first.mdl, first.mdx), (rebuilt.mdl, rebuilt.mdx));
        }
    }
}
