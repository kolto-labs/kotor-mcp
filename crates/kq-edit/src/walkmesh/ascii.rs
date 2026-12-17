//! Flat MDLOps WOK and PWK text. The native writer regenerates all derived tables.

use std::{fmt::Write, str::FromStr};

use anyhow::{bail, ensure, Context, Result};

use super::{ObjectWalkmeshSource, ObjectWalkmeshTriangle, WalkmeshSource, WalkmeshTriangle};

fn values<const N: usize, T: FromStr>(fields: &[&str]) -> Result<[T; N]> {
    ensure!(fields.len() == N, "expected {N} fields");
    fields
        .iter()
        .map(|field| {
            field
                .parse()
                .map_err(|_| anyhow::anyhow!("invalid value {field}"))
        })
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| anyhow::anyhow!("expected {N} fields"))
}

fn rows<'a, T>(
    lines: &mut impl Iterator<Item = Vec<&'a str>>,
    count: &str,
    parse: impl Fn(&[&str]) -> Result<T>,
) -> Result<Vec<T>> {
    let count = count.parse::<u32>().context("invalid walkmesh row count")?;
    (0..count)
        .map(|row| {
            let fields = lines.next().context("truncated walkmesh table")?;
            parse(&fields).with_context(|| format!("walkmesh table row {}", row + 1))
        })
        .collect()
}

fn fields(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let fields: Vec<_> = line.split('#').next()?.split_whitespace().collect();
            (!fields.is_empty()).then_some(fields)
        })
}

pub(super) fn parse(text: &str) -> Result<WalkmeshSource> {
    let mut lines = fields(text);
    let mesh = read_mesh(&mut lines, true)?;
    ensure!(
        lines.next().is_none(),
        "expected one complete area walkmesh node"
    );
    Ok(mesh)
}

pub(super) fn parse_placeable(text: &str) -> Result<ObjectWalkmeshSource> {
    let mut lines = fields(text);
    let mesh = read_mesh(&mut lines, false)?;
    let mut hooks = [None; 2];
    while let Some(header) = lines.next() {
        let ["node", "dummy", name] = header.as_slice() else {
            bail!("expected a placeable use hook node");
        };
        let name = name.to_ascii_lowercase();
        let index = if name.ends_with("use01") {
            0
        } else if name.ends_with("use02") {
            1
        } else {
            bail!("unsupported placeable hook {name}");
        };
        let mut coordinates = None;
        let mut ended = false;
        for line in lines.by_ref() {
            match line.as_slice() {
                ["parent", _] => {}
                ["position", values_at @ ..] if coordinates.is_none() => {
                    coordinates = Some(values(values_at)?);
                }
                ["endnode"] => {
                    ended = true;
                    break;
                }
                _ => bail!("unsupported placeable hook field: {}", line.join(" ")),
            }
        }
        ensure!(ended, "incomplete placeable hook {name}");
        let coordinates = coordinates.context("placeable hook needs a position")?;
        ensure!(
            hooks[index].replace(coordinates).is_none(),
            "duplicate placeable hook {name}"
        );
    }
    Ok(ObjectWalkmeshSource {
        vertices: mesh.vertices,
        triangles: mesh
            .triangles
            .into_iter()
            .map(|face| ObjectWalkmeshTriangle {
                vertices: face.vertices,
                material: face.material,
            })
            .collect(),
        relative_hooks: hooks.map(|hook| hook.unwrap_or_default()),
        absolute_hooks: [[0.; 3]; 2],
        position: mesh.position,
    })
}

fn read_mesh<'a>(
    lines: &mut impl Iterator<Item = Vec<&'a str>>,
    area: bool,
) -> Result<WalkmeshSource> {
    let header = lines.next().context("missing walkmesh node")?;
    ensure!(
        matches!(
            header.as_slice(),
            ["node", "trimesh" | "aabb", _] | ["node", "aabb"]
        ),
        "expected one ASCII walkmesh node"
    );
    ensure!(
        area || matches!(header.as_slice(), ["node", "trimesh", _]),
        "expected a placeable trimesh"
    );
    let mut position = None;
    let mut vertices = None;
    let mut faces = None;
    let mut links = None;
    let mut ended = false;
    while let Some(fields) = lines.next() {
        match fields.as_slice() {
            ["parent", _] | ["bitmap", "NULL" | "null"] => {}
            ["position", coordinates @ ..] if position.is_none() => {
                position = Some(values(coordinates)?);
            }
            ["orientation", coordinates @ ..] => {
                let q = values::<4, f32>(coordinates)?;
                ensure!(
                    q == [1., 0., 0., 0.] || q == [0., 0., 0., 1.],
                    "nonidentity walkmesh orientation is unsupported"
                );
            }
            ["verts", count] if vertices.is_none() => {
                vertices = Some(rows(lines, count, values::<3, f32>)?);
            }
            ["faces", count] if faces.is_none() => {
                faces = Some(rows(lines, count, |fields| {
                    let [a, b, c, _, _, _, _, material] = values::<8, i64>(fields)?;
                    Ok(WalkmeshTriangle {
                        vertices: [a.try_into()?, b.try_into()?, c.try_into()?],
                        material: material.try_into()?,
                        walkable: None,
                        transitions: [None; 3],
                    })
                })?);
            }
            ["roomlinks", count] if area && links.is_none() => {
                links = Some(rows(lines, count, values::<2, u32>)?);
            }
            ["aabb"] if area && faces.is_some() => {
                // PyKotor writes a terminal AABB block. Validate its rows,
                // then regenerate the tree rather than trusting those bounds.
                for fields in lines.by_ref() {
                    if fields.as_slice() == ["endnode"] {
                        ended = true;
                        break;
                    }
                    let [bounds @ .., face] = fields.as_slice() else {
                        bail!("invalid AABB row");
                    };
                    ensure!(
                        values::<6, f32>(bounds)?.iter().all(|n| n.is_finite()),
                        "nonfinite AABB coordinate"
                    );
                    face.parse::<i32>().context("invalid AABB face")?;
                }
                break;
            }
            ["endnode"] => {
                ended = true;
                break;
            }
            _ => bail!("unsupported walkmesh directive: {}", fields.join(" ")),
        }
    }
    ensure!(ended, "incomplete walkmesh node");
    let mut triangles = faces.context("missing walkmesh faces")?;
    for [edge, room] in links.unwrap_or_default() {
        let face = triangles
            .get_mut((edge / 3) as usize)
            .with_context(|| format!("roomlink references nonexistent edge {edge}"))?;
        ensure!(
            face.transitions[(edge % 3) as usize]
                .replace(room)
                .is_none(),
            "duplicate roomlink for edge {edge}"
        );
    }
    Ok(WalkmeshSource {
        vertices: vertices.context("missing walkmesh vertices")?,
        triangles,
        position: position.unwrap_or_default(),
    })
}

pub(super) fn write(mesh: &WalkmeshSource, name: &str) -> Result<String> {
    ensure!(
        mesh.triangles.iter().all(|face| face.walkable.is_none()),
        "ASCII WOK cannot store a custom walkability override; use walkmesh-source"
    );
    let mut text = write_mesh(
        name,
        name,
        mesh.position,
        &mesh.vertices,
        mesh.triangles.iter().map(|f| (f.vertices, f.material)),
    )?;
    let mut links = Vec::new();
    for (index, face) in mesh.triangles.iter().enumerate() {
        for (edge, room) in face.transitions.iter().enumerate() {
            if let Some(room) = room {
                links.push((index * 3 + edge, room));
            }
        }
    }
    if !links.is_empty() {
        writeln!(text, "  roomlinks {}", links.len())?;
        for (edge, room) in links {
            writeln!(text, "    {edge} {room}")?;
        }
    }
    writeln!(text, "endnode")?;
    Ok(text)
}

pub(super) fn write_placeable(mesh: &ObjectWalkmeshSource, name: &str) -> Result<String> {
    ensure!(
        mesh.absolute_hooks.iter().all(|hook| *hook == [0.; 3]),
        "ASCII PWK cannot store absolute hooks; use walkmesh-source"
    );
    let parent = format!("{name}_pwk");
    let mut text = write_mesh(
        name,
        &parent,
        mesh.position,
        &mesh.vertices,
        mesh.triangles
            .iter()
            .map(|face| (face.vertices, face.material)),
    )?;
    writeln!(text, "endnode")?;
    for (index, [x, y, z]) in mesh.relative_hooks.iter().enumerate() {
        writeln!(
            text,
            "node dummy pwk_use0{}\n  parent {parent}\n  position {x} {y} {z}\nendnode",
            index + 1,
        )?;
    }
    Ok(text)
}

fn write_mesh(
    name: &str,
    parent: &str,
    position: [f32; 3],
    vertices: &[[f32; 3]],
    faces: impl ExactSizeIterator<Item = ([u32; 3], u32)>,
) -> Result<String> {
    ensure!(
        !name.is_empty() && !name.chars().any(|c| c.is_whitespace() || c == '#'),
        "invalid ASCII walkmesh name"
    );
    let mut text = format!(
        "node trimesh {name}_wg\n  parent {parent}\n  position {} {} {}\n  orientation 1 0 0 0\n  bitmap NULL\n",
        position[0], position[1], position[2],
    );
    writeln!(text, "  verts {}", vertices.len())?;
    for [x, y, z] in vertices {
        writeln!(text, "    {x} {y} {z}")?;
    }
    writeln!(text, "  faces {}", faces.len())?;
    for ([a, b, c], material) in faces {
        writeln!(text, "    {a} {b} {c} 1 0 0 0 {material}")?;
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_placeable_use_hooks() {
        let source = ObjectWalkmeshSource {
            vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 1., 1.]],
            triangles: vec![ObjectWalkmeshTriangle {
                vertices: [0, 1, 2],
                material: 7,
            }],
            relative_hooks: [[-1., 2., 3.], [4., -5., 6.]],
            absolute_hooks: [[0.; 3]; 2],
            position: [3., 2., 1.],
        };
        let bytes = source.encode().unwrap();
        let text =
            crate::walkmesh::ascii_from_binary(&bytes, std::path::Path::new("beacon.pwk")).unwrap();
        let projected = parse_placeable(&text).unwrap();
        assert_eq!(projected.relative_hooks, source.relative_hooks);
        assert_eq!(projected.encode().unwrap(), bytes);
        let duplicate = text.replace("pwk_use02", "pwk_use01");
        assert!(parse_placeable(&duplicate)
            .unwrap_err()
            .to_string()
            .contains("duplicate placeable hook"));
    }

    #[test]
    fn round_trips_mdlops_roomlinks() {
        let text = "node trimesh bridge_wg
 parent bridge
 position 0 0 0
 orientation 1 0 0 0
 bitmap NULL
 verts 3
  0 0 0
  2 0 0
  0 1 0
 faces 1
  0 1 2 1 0 0 0 1
 roomlinks 1
  1 4
 endnode
";
        let mesh = parse(text).unwrap();
        assert_eq!(mesh.triangles[0].transitions, [None, Some(4), None]);
        let encoded = mesh.encode().unwrap();
        let ascii =
            crate::walkmesh::ascii_from_binary(&encoded, std::path::Path::new("bridge.wok"))
                .unwrap();
        assert_eq!(parse(&ascii).unwrap().encode().unwrap(), encoded);
        assert!(parse(&text.replace("1 4\n", "3 4\n"))
            .unwrap_err()
            .to_string()
            .contains("nonexistent edge"));
    }
}
