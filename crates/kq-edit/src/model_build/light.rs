//! Static light nodes in the flat and brace-delimited ASCII model dialects.

use std::{collections::HashSet, fmt::Write};

use anyhow::{bail, ensure, Context, Result};
use kq_format::mdl::{controller_id, Node, NodeKind, Quat};
use odyssey_formats::mdl::{StaticTileLight, TileFlare};

use super::ascii::{numbers, rows};

#[derive(Default)]
pub(super) struct LightSource {
    pub(super) name: String,
    pub(super) rest_orientation: Option<[f32; 4]>,
    fields: StaticTileLight<'static>,
    textures: Vec<String>,
    sizes: Vec<f32>,
    positions: Vec<f32>,
    colors: Vec<[f32; 3]>,
    controller_order: Vec<u32>,
}

impl LightSource {
    pub fn flares(&self) -> Vec<TileFlare<'_>> {
        self.textures
            .iter()
            .zip(&self.sizes)
            .zip(&self.positions)
            .zip(&self.colors)
            .map(|(((texture, &size), &position), &color_shift)| TileFlare {
                texture,
                size,
                position,
                color_shift,
            })
            .collect()
    }

    pub fn as_light<'a>(&'a self, flares: &'a [TileFlare<'a>]) -> StaticTileLight<'a> {
        StaticTileLight {
            node_name: &self.name,
            flares,
            controller_order: &self.controller_order,
            ..self.fields
        }
    }
}

pub(super) fn read<'a>(
    name: &str,
    lines: &mut impl Iterator<Item = (usize, Vec<&'a str>)>,
    preserve_controller_order: bool,
) -> Result<(String, LightSource)> {
    let mut light = LightSource {
        name: name.into(),
        ..Default::default()
    };
    let mut braced = false;
    let mut parent = None;
    let mut flare_count = None;
    let mut unkeyed_position = None;
    let mut seen = HashSet::new();
    while let Some((line, fields)) = lines.next() {
        let result = (|| -> Result<bool> {
            let directive = fields[0].to_ascii_lowercase();
            let mut key = directive.as_str();
            let mut values = &fields[1..];
            let keyed_orientation = key == "orientationkey";
            let keyed_position = key == "positionkey";
            let row;
            if key == "priority" {
                key = "lightpriority";
            }
            if matches!(
                key,
                "positionkey"
                    | "orientationkey"
                    | "colorkey"
                    | "radiuskey"
                    | "shadowradiuskey"
                    | "verticaldisplacementkey"
                    | "multiplierkey"
            ) {
                ensure!(
                    values.is_empty(),
                    "expected one static light controller row"
                );
                let (_, fields) = lines.next().context("missing light controller row")?;
                row = fields;
                let [time, data @ ..] = row.as_slice() else {
                    bail!("missing light controller time");
                };
                ensure!(
                    time.parse::<f32>()? == 0.,
                    "static light controller must use time zero"
                );
                let (_, end) = lines.next().context("unterminated light controller")?;
                ensure!(
                    end.len() == 1 && end[0].eq_ignore_ascii_case("endlist"),
                    "expected exactly one static light controller row"
                );
                key = key.strip_suffix("key").unwrap();
                values = data;
            }
            if values.is_empty()
                && matches!(
                    key,
                    "ambientonly" | "affectdynamic" | "shadow" | "flare" | "fadinglight"
                )
            {
                values = &["1"];
            }
            let unique_key = if keyed_orientation {
                "orientationquat"
            } else if keyed_position {
                "positionkey"
            } else {
                key
            };
            ensure!(
                seen.insert(unique_key.to_owned()),
                "duplicate light directive {key}"
            );
            if preserve_controller_order && braced {
                let controller = match key {
                    "position" if keyed_position => Some("position"),
                    "orientation" if keyed_orientation => Some("orientation"),
                    "color" | "radius" | "shadowradius" | "verticaldisplacement" | "multiplier" => {
                        Some(key)
                    }
                    _ => None,
                };
                if let Some(controller) = controller {
                    let kind = controller_id(NodeKind::Light, controller)
                        .context("unknown light controller")?;
                    light.controller_order.push(kind);
                }
            }
            match (key, values) {
                ("{", []) if seen.len() == 1 => braced = true,
                ("parent", [value]) => parent = Some((*value).to_owned()),
                ("position", values) if keyed_position => {
                    light.fields.position = numbers(values)?;
                }
                ("position", values) => unkeyed_position = Some(numbers(values)?),
                ("restposition", values) if !braced => {
                    light.fields.rest_position = numbers(values)?;
                }
                ("restorientationquat", values) if !braced => {
                    light.rest_orientation = Some(numbers(values)?);
                }
                ("orientation", values) if keyed_orientation => {
                    let [x, y, z, angle] = numbers(values)?;
                    let q = Quat::from_axis_angle([x, y, z], angle);
                    light.fields.orientation = Some([q.x, q.y, q.z, q.w]);
                }
                ("orientationquat", values) if !braced => {
                    light.fields.orientation = Some(numbers(values)?);
                }
                ("orientation", values) => {
                    let orientation = numbers::<4>(values)?;
                    let identity = if braced {
                        orientation == [0., 0., 0., 1.] || orientation == [0., 0., 0., -1.]
                    } else {
                        orientation[3] == 0.
                    };
                    ensure!(identity, "tile light must use identity orientation");
                }
                ("controllerorder", [_, ..]) if !braced => {
                    light.controller_order = values
                        .iter()
                        .map(|value| value.parse::<u32>())
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                }
                ("color", values) => light.fields.color = Some(numbers(values)?),
                ("radius", values) => light.fields.radius = Some(scalar(values)?),
                ("shadowradius", values) => light.fields.shadow_radius = Some(scalar(values)?),
                ("verticaldisplacement", values) => {
                    light.fields.vertical_displacement = Some(scalar(values)?)
                }
                ("multiplier", values) => light.fields.multiplier = Some(scalar(values)?),
                ("flareradius", values) => light.fields.flare_radius = scalar(values)?,
                ("lightpriority", [value]) => light.fields.priority = value.parse()?,
                ("ndynamictype", [value]) => light.fields.dynamic_type = value.parse()?,
                ("ambientonly", [value]) => light.fields.ambient_only = flag(value)?,
                ("affectdynamic", [value]) => light.fields.affect_dynamic = flag(value)?,
                ("shadow", [value]) => light.fields.shadow = flag(value)?,
                ("flare", [value]) => light.fields.flare = flag(value)?,
                ("fadinglight", [value]) => light.fields.fading_light = flag(value)?,
                ("lensflares", [count]) => flare_count = Some(count.parse::<usize>()?),
                ("flaresizes", [count]) => light.sizes = rows(lines, count, scalar)?,
                ("flarepositions", [count]) => light.positions = rows(lines, count, scalar)?,
                ("flarecolorshifts", [count]) => light.colors = rows(lines, count, numbers::<3>)?,
                ("texturenames", [count]) => {
                    light.textures = rows(lines, count, |row| {
                        let [value] = row else {
                            bail!("expected one flare texture name");
                        };
                        Ok((*value).into())
                    })?;
                }
                ("endnode" | "}", []) if (key == "}") == braced => return Ok(true),
                _ => bail!(
                    "unsupported light directive or value: {key} {}",
                    fields.join(" ")
                ),
            }
            Ok(false)
        })();
        if result.with_context(|| format!("ASCII MDL line {line}"))? {
            if preserve_controller_order && braced && !seen.contains("positionkey") {
                // The binary writer always emits a time-zero position.
                let position = controller_id(NodeKind::Light, "position")
                    .context("unknown light position controller")?;
                light.controller_order.insert(0, position);
            }
            if let Some(position) = unkeyed_position {
                if seen.contains("positionkey") {
                    ensure!(
                        !seen.contains("restposition"),
                        "light rest position was supplied twice"
                    );
                    light.fields.rest_position = position;
                } else {
                    light.fields.position = position;
                }
            }
            ensure!(
                flare_count.is_none_or(|n| n == light.textures.len()),
                "lensflares count does not match flare arrays"
            );
            ensure!(
                [light.sizes.len(), light.positions.len(), light.colors.len()]
                    .iter()
                    .all(|&count| count == light.textures.len()),
                "light flare arrays must contain the same number of entries"
            );
            return Ok((parent.context("light needs a parent")?, light));
        }
    }
    bail!("unterminated light node")
}

fn scalar(values: &[&str]) -> Result<f32> {
    let [value] = numbers(values)?;
    Ok(value)
}

fn flag(value: &str) -> Result<bool> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => bail!("light flags must be 0 or 1"),
    }
}

pub(super) fn write(out: &mut String, root: &str, node: &Node, pykotor: bool) -> Result<()> {
    let light = node
        .light
        .as_ref()
        .context("light node has no light data")?;
    writeln!(out, "node light {}\n  parent {root}", node.name)?;
    let p = node.position;
    if pykotor {
        writeln!(out, "  position {} {} {}", p.x, p.y, p.z)?;
    } else if [p.x, p.y, p.z]
        .into_iter()
        .any(|value| value.to_bits() != 0)
    {
        writeln!(out, "  restposition {} {} {}", p.x, p.y, p.z)?;
    }
    let q = node.orientation;
    let orientation = [q.x, q.y, q.z, q.w];
    if orientation.map(f32::to_bits) != [0., 0., 0., 1_f32].map(f32::to_bits) {
        ensure!(!pykotor, "use mdl-ascii for a light's header orientation");
        let [x, y, z, w] = orientation;
        writeln!(out, "  restorientationquat {x} {y} {z} {w}")?;
    }
    writeln!(out, "  flareradius {}", light.flareradius)?;
    for (key, value) in [
        ("lightpriority", light.lightpriority),
        ("ambientonly", light.ambientonly),
        ("ndynamictype", light.ndynamictype),
        ("affectdynamic", light.affectdynamic),
        ("shadow", light.shadow),
        ("flare", light.flare),
        ("fadinglight", light.fadinglight),
    ] {
        writeln!(out, "  {key} {value}")?;
    }
    if node
        .controllers
        .windows(2)
        .any(|rows| rows[0].controller_type > rows[1].controller_type)
    {
        ensure!(
            !pykotor,
            "use mdl-ascii for the original light controller order"
        );
        write!(out, "  controllerorder")?;
        for controller in &node.controllers {
            write!(out, " {}", controller.controller_type)?;
        }
        writeln!(out)?;
    }
    for controller in &node.controllers {
        let [row] = controller.rows.as_slice() else {
            bail!("light export requires static controllers");
        };
        ensure!(
            row.time == 0. && !controller.bezier,
            "light export requires static controllers"
        );
        let (key, width) = match controller.controller_type {
            8 => ("position", 3),
            20 => ("orientationquat", 4),
            76 => ("color", 3),
            88 => ("radius", 1),
            96 => ("shadowradius", 1),
            100 => ("verticaldisplacement", 1),
            140 => ("multiplier", 1),
            _ => bail!(
                "unsupported static light controller {}",
                controller.controller_type
            ),
        };
        ensure!(
            row.data.len() == width,
            "invalid static light controller width"
        );
        if pykotor && key == "orientationquat" {
            let [x, y, z, w] = row.data.as_slice().try_into()?;
            let [axis_x, axis_y, axis_z, angle] = super::ascii::exact_axis_angle([x, y, z, w])
                .context("use mdl-ascii for an exact light quaternion")?;
            writeln!(
                out,
                "  orientationkey\n    0 {axis_x} {axis_y} {axis_z} {angle}\n  endlist"
            )?;
            continue;
        }
        if pykotor && key == "position" {
            let [x, y, z] = row.data.as_slice().try_into()?;
            writeln!(out, "  positionkey\n    0 {x} {y} {z}\n  endlist")?;
            continue;
        }
        // PyKotor's scalar radius setter aliases flare_radius. A controller
        // row keeps these two fields distinct in its ASCII reader.
        if pykotor && key == "radius" {
            writeln!(out, "  radiuskey\n    0 {}\n  endlist", row.data[0])?;
            continue;
        }
        write!(out, "  {key}")?;
        for value in &row.data {
            write!(out, " {value}")?;
        }
        out.push('\n');
    }
    for (key, values) in [
        ("flaresizes", &light.flaresizes),
        ("flarepositions", &light.flarepositions),
    ] {
        if !values.is_empty() {
            writeln!(out, "  {key} {}", values.len())?;
            for value in values {
                writeln!(out, "    {value}")?;
            }
        }
    }
    if !light.flarecolorshifts.is_empty() {
        writeln!(out, "  flarecolorshifts {}", light.flarecolorshifts.len())?;
        for c in &light.flarecolorshifts {
            writeln!(out, "    {} {} {}", c.x, c.y, c.z)?;
        }
    }
    if !light.texturenames.is_empty() {
        writeln!(out, "  texturenames {}", light.texturenames.len())?;
        for value in &light.texturenames {
            writeln!(out, "    {value}")?;
        }
    }
    writeln!(out, "endnode")?;
    Ok(())
}
