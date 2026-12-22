use super::animation::{key_values, orientation_key, read_keys};
use super::ascii::numbers;
use anyhow::{bail, ensure, Context, Result};
use kq_format::mdl::{Node, Quat};
use odyssey_formats::mdl::{TileGroup, TileReference};
use std::{collections::HashSet, fmt::Write, iter::Peekable};

pub(super) struct Group {
    name: String,
    parent: String,
    position: [f32; 3],
    orientation: [f32; 4],
}

impl Group {
    pub(super) fn as_wire(&self) -> TileGroup<'_> {
        TileGroup {
            name: &self.name,
            parent: &self.parent,
            position: self.position,
            orientation: self.orientation,
        }
    }
}

#[derive(Default)]
struct ReferenceFields {
    model: String,
    reattachable: i32,
}

pub(super) struct ReferenceSource {
    node: Group,
    fields: ReferenceFields,
}

impl ReferenceSource {
    pub(super) fn as_wire(&self) -> TileReference<'_> {
        TileReference {
            node_name: &self.node.name,
            model: &self.fields.model,
            reattachable: self.fields.reattachable,
            position: self.node.position,
            orientation: self.node.orientation,
        }
    }

    pub(super) fn parent(&self) -> &str {
        &self.node.parent
    }
}

pub(super) fn read_reference<'a>(
    name: &str,
    lines: &mut Peekable<impl Iterator<Item = (usize, Vec<&'a str>)>>,
) -> Result<ReferenceSource> {
    let mut fields = ReferenceFields::default();
    let node = read_node(name, lines, Some(&mut fields))?;
    Ok(ReferenceSource { node, fields })
}

pub(super) fn read<'a>(
    name: &str,
    lines: &mut Peekable<impl Iterator<Item = (usize, Vec<&'a str>)>>,
) -> Result<Group> {
    read_node(name, lines, None)
}

fn read_node<'a>(
    name: &str,
    lines: &mut Peekable<impl Iterator<Item = (usize, Vec<&'a str>)>>,
    mut reference: Option<&mut ReferenceFields>,
) -> Result<Group> {
    let mut parent = None;
    let mut position = [0.; 3];
    let mut orientation = [0., 0., 0., 1.];
    let mut braced = false;
    let mut position_key = None;
    let mut echoed_orientation = None;
    let mut seen = HashSet::new();
    while let Some((line, fields)) = lines.next() {
        let result = (|| -> Result<bool> {
            let mut key = fields[0].to_ascii_lowercase();
            if key == "model" && reference.is_some() {
                key = "refmodel".into();
            }
            let directive = if key == "orientationquat" {
                "orientation"
            } else {
                &key
            };
            ensure!(
                seen.insert(directive.to_owned()),
                "duplicate node directive {key}"
            );
            match (key.as_str(), &fields[1..]) {
                ("{", []) if seen.len() == 1 => braced = true,
                ("parent", [value]) => parent = Some((*value).to_owned()),
                ("refmodel", [value]) if reference.is_some() => {
                    reference
                        .as_deref_mut()
                        .context("expected a reference node")?
                        .model = (*value).into();
                }
                ("refmodel", []) if reference.is_some() && braced => {}
                ("reattachable", []) if reference.is_some() => {
                    reference
                        .as_deref_mut()
                        .context("expected a reference node")?
                        .reattachable = 1;
                }
                ("reattachable", [value]) if reference.is_some() => {
                    reference
                        .as_deref_mut()
                        .context("expected a reference node")?
                        .reattachable = match value.to_ascii_lowercase().as_str() {
                        "true" => 1,
                        "false" => 0,
                        _ => value.parse().context("expected a reattachment flag")?,
                    };
                }
                ("position", values) => position = numbers(values)?,
                ("orientationquat", values) if !braced => orientation = numbers(values)?,
                ("orientation", values) => {
                    let [x, y, z, w] = numbers(values)?;
                    orientation = if braced {
                        [x, y, z, w]
                    } else {
                        let q = Quat::from_axis_angle([x, y, z], w);
                        [q.x, q.y, q.z, q.w]
                    };
                }
                // PyKotor also serializes the static transform as time-zero keys.
                ("positionkey", count) if braced => {
                    let keys = read_keys(lines, count, key_values::<3>)?;
                    let [key] = keys.as_slice() else {
                        bail!("static dummy position needs one time-zero key");
                    };
                    ensure!(
                        key.time == 0.,
                        "static dummy position needs a time-zero key"
                    );
                    position_key = Some(key.value);
                }
                ("orientationkey", count) if braced => {
                    let keys = read_keys(lines, count, orientation_key)?;
                    let [key] = keys.as_slice() else {
                        bail!("static dummy orientation needs one time-zero key");
                    };
                    ensure!(
                        key.time == 0.,
                        "static dummy orientation needs a time-zero key"
                    );
                    echoed_orientation = Some(key.value);
                }
                ("endnode" | "}", []) if (key == "}") == braced => return Ok(true),
                _ => bail!("unsupported node directive {key}"),
            }
            Ok(false)
        })();
        if result.with_context(|| format!("ASCII MDL line {line}"))? {
            ensure!(
                position_key.is_none_or(|key| key == position),
                "static dummy position and its time-zero key disagree"
            );
            ensure!(
                echoed_orientation.is_none_or(|key| {
                    [1., -1.].into_iter().any(|sign| {
                        key.iter()
                            .zip(orientation)
                            .all(|(a, b)| (a - sign * b).abs() <= 0.000002)
                    })
                }),
                "static dummy orientation and its time-zero key disagree"
            );
            return Ok(Group {
                name: name.into(),
                parent: parent.context("node needs a parent")?,
                position,
                orientation,
            });
        }
    }
    bail!("unterminated transform node")
}

pub(super) fn write(text: &mut String, node: &Node, parent: &str, pykotor: bool) -> Result<()> {
    write_transform(text, node, parent, "dummy", pykotor)?;
    finish_node(text, pykotor)
}

pub(super) fn write_reference(
    text: &mut String,
    node: &Node,
    parent: &str,
    pykotor: bool,
) -> Result<()> {
    let reference = node
        .reference
        .as_ref()
        .context("reference node payload missing")?;
    write_transform(text, node, parent, "reference", pykotor)?;
    if !reference.refmodel.is_empty() {
        writeln!(text, "  refmodel {}", reference.refmodel)?;
    }
    writeln!(text, "  reattachable {}", reference.reattachable)?;
    finish_node(text, pykotor)
}

fn write_transform(
    text: &mut String,
    node: &Node,
    parent: &str,
    kind: &str,
    pykotor: bool,
) -> Result<()> {
    writeln!(text, "node {kind} {}", node.name)?;
    if pykotor {
        writeln!(text, "{{")?;
    }
    writeln!(text, "  parent {parent}")?;
    let p = node.position;
    writeln!(text, "  position {} {} {}", p.x, p.y, p.z)?;
    let q = node.orientation;
    if pykotor {
        writeln!(text, "  orientation {} {} {} {}", q.x, q.y, q.z, q.w)?;
    } else {
        let length = q.x.hypot(q.y).hypot(q.z);
        let [x, y, z] = if length == 0. {
            [0., 0., 1.]
        } else {
            [q.x / length, q.y / length, q.z / length]
        };
        let angle = 2. * length.atan2(q.w);
        let rebuilt = Quat::from_axis_angle([x, y, z], angle);
        if [rebuilt.x, rebuilt.y, rebuilt.z, rebuilt.w].map(f32::to_bits)
            == [q.x, q.y, q.z, q.w].map(f32::to_bits)
        {
            writeln!(text, "  orientation {x} {y} {z} {angle}")?;
        } else {
            writeln!(text, "  orientationquat {} {} {} {}", q.x, q.y, q.z, q.w)?;
        }
    }
    Ok(())
}

fn finish_node(text: &mut String, pykotor: bool) -> Result<()> {
    writeln!(text, "{}", if pykotor { "}" } else { "endnode" })?;
    Ok(())
}

/// The compiler numbers nodes by type, then by local input order within each type.
/// Visit the physical graph for parent names and recover that input order by ID.
pub(super) fn ordered_nodes<'a>(root_name: &'a str, nodes: &'a [Node]) -> Vec<(&'a str, &'a Node)> {
    let mut pending: Vec<_> = nodes.iter().map(|node| (root_name, node)).collect();
    let mut ordered = Vec::new();
    while let Some((parent, node)) = pending.pop() {
        ordered.push((parent, node));
        pending.extend(
            node.children
                .iter()
                .map(|child| (node.name.as_str(), child)),
        );
    }
    ordered.sort_by_key(|(_, node)| node.node_id);
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use kq_format::mdl::NodeKind;

    #[test]
    fn native_dummy_export_keeps_quaternion_when_axis_angle_would_round() {
        let node = Node {
            kind: NodeKind::Dummy,
            name: "group".into(),
            orientation: Quat {
                x: 0.1,
                y: -0.2,
                z: 0.3,
                w: 0.927362,
            },
            ..Default::default()
        };
        let mut text = String::new();
        write(&mut text, &node, "room", false).unwrap();
        assert!(text.contains("orientationquat"), "{text}");
        let read_body = |body: &str| {
            let mut lines = body
                .lines()
                .enumerate()
                .skip(1)
                .map(|(line, row)| (line + 1, row.split_whitespace().collect()))
                .peekable();
            read("group", &mut lines)
        };
        let rebuilt = read_body(&text).unwrap();
        let q = node.orientation;
        assert_eq!(
            rebuilt.orientation.map(f32::to_bits),
            [q.x, q.y, q.z, q.w].map(f32::to_bits)
        );
        assert!(read_body(&text.replace("endnode", "orientation 0 0 1 0\nendnode")).is_err());
    }
}
