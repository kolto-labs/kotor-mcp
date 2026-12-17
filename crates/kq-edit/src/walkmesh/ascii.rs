//! Flat MDLOps WOK text. The native writer regenerates all derived tables.

use std::{fmt::Write, str::FromStr};

use anyhow::{bail, ensure, Context, Result};

use super::{WalkmeshSource, WalkmeshTriangle};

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

pub(super) fn parse(text: &str) -> Result<WalkmeshSource> {
    let mut lines = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let fields: Vec<_> = line.split('#').next()?.split_whitespace().collect();
            (!fields.is_empty()).then_some(fields)
        });
    let header = lines.next().context("missing walkmesh node")?;
    ensure!(
        matches!(
            header.as_slice(),
            ["node", "trimesh" | "aabb", _] | ["node", "aabb"]
        ),
        "expected one ASCII walkmesh node"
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
                vertices = Some(rows(&mut lines, count, values::<3, f32>)?);
            }
            ["faces", count] if faces.is_none() => {
                faces = Some(rows(&mut lines, count, |fields| {
                    let [a, b, c, _, _, _, _, material] = values::<8, i64>(fields)?;
                    Ok(WalkmeshTriangle {
                        vertices: [a.try_into()?, b.try_into()?, c.try_into()?],
                        material: material.try_into()?,
                        walkable: None,
                        transitions: [None; 3],
                    })
                })?);
            }
            ["roomlinks", count] if links.is_none() => {
                links = Some(rows(&mut lines, count, values::<2, u32>)?);
            }
            ["aabb"] if faces.is_some() => {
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
    ensure!(
        ended && lines.next().is_none(),
        "expected one complete walkmesh node"
    );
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
    ensure!(
        !name.is_empty() && !name.chars().any(|c| c.is_whitespace() || c == '#'),
        "invalid ASCII walkmesh name"
    );
    let mut text = format!(
        "node trimesh {name}_wg\n  parent {name}\n  position {} {} {}\n  orientation 1 0 0 0\n  bitmap NULL\n",
        mesh.position[0], mesh.position[1], mesh.position[2],
    );
    writeln!(text, "  verts {}", mesh.vertices.len())?;
    for [x, y, z] in &mesh.vertices {
        writeln!(text, "    {x} {y} {z}")?;
    }
    writeln!(text, "  faces {}", mesh.triangles.len())?;
    let mut links = Vec::new();
    for (index, face) in mesh.triangles.iter().enumerate() {
        let [a, b, c] = face.vertices;
        writeln!(text, "    {a} {b} {c} 1 0 0 0 {}", face.material)?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
            crate::walkmesh::area_ascii_from_binary(&encoded, std::path::Path::new("bridge.wok"))
                .unwrap();
        assert_eq!(parse(&ascii).unwrap().encode().unwrap(), encoded);
        assert!(parse(&text.replace("1 4\n", "3 4\n"))
            .unwrap_err()
            .to_string()
            .contains("nonexistent edge"));
    }
}
