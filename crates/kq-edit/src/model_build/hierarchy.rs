use super::ascii::numbers;
use anyhow::{bail, ensure, Context, Result};
use kq_format::mdl::{Node, Quat};
use odyssey_formats::mdl::TileGroup;
use std::{collections::HashSet, fmt::Write};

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

pub(super) fn read<'a>(
    name: &str,
    lines: &mut impl Iterator<Item = (usize, Vec<&'a str>)>,
) -> Result<Group> {
    let mut parent = None;
    let mut position = [0.; 3];
    let mut orientation = [0., 0., 0., 1.];
    let mut braced = false;
    let mut seen = HashSet::new();
    for (line, fields) in lines {
        let result = (|| -> Result<bool> {
            let key = fields[0].to_ascii_lowercase();
            ensure!(seen.insert(key.clone()), "duplicate dummy directive {key}");
            match (key.as_str(), &fields[1..]) {
                ("{", []) if seen.len() == 1 => braced = true,
                ("parent", [value]) => parent = Some((*value).to_owned()),
                ("position", values) => position = numbers(values)?,
                ("orientation", values) => {
                    let [x, y, z, w] = numbers(values)?;
                    orientation = if braced {
                        [x, y, z, w]
                    } else {
                        let q = Quat::from_axis_angle([x, y, z], w);
                        [q.x, q.y, q.z, q.w]
                    };
                }
                ("endnode" | "}", []) if (key == "}") == braced => return Ok(true),
                _ => bail!("unsupported dummy directive {key}"),
            }
            Ok(false)
        })();
        if result.with_context(|| format!("ASCII MDL line {line}"))? {
            return Ok(Group {
                name: name.into(),
                parent: parent.context("dummy needs a parent")?,
                position,
                orientation,
            });
        }
    }
    bail!("unterminated dummy node")
}

pub(super) fn write(text: &mut String, node: &Node, parent: &str, pykotor: bool) -> Result<()> {
    writeln!(text, "node dummy {}", node.name)?;
    if pykotor {
        writeln!(text, "{{")?;
    }
    writeln!(text, "  parent {parent}")?;
    let p = node.position;
    writeln!(text, "  position {} {} {}", p.x, p.y, p.z)?;
    let q = node.orientation;
    if pykotor {
        writeln!(text, "  orientation {} {} {} {}", q.x, q.y, q.z, q.w)?;
        writeln!(text, "}}")?;
    } else {
        let length = q.x.hypot(q.y).hypot(q.z);
        if length == 0. {
            writeln!(text, "  orientation 0 0 1 {}", 2. * length.atan2(q.w))?;
        } else {
            writeln!(
                text,
                "  orientation {} {} {} {}",
                q.x / length,
                q.y / length,
                q.z / length,
                2. * length.atan2(q.w)
            )?;
        }
        writeln!(text, "endnode")?;
    }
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
