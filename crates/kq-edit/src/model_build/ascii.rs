//! Strict input for the PC tile encoder. The inspection reader accepts a
//! wider dialect, including properties that the encoder cannot write.

use std::collections::{HashMap, HashSet};

use anyhow::{bail, ensure, Context, Result};
use odyssey_formats::mdl::{
    set_pc_model_bounds, set_pc_model_mesh_statistics, MeshHeaderAppearance, MeshStatistics,
    MeshUvAnimation, ModelBounds, ModelClassification, TileMeshAppearance, TileSettings,
};

use super::{MeshLightmap, MeshVertex, StaticMesh};

type Position = [f32; 3];

pub(super) fn exact_axis_angle(quaternion: [f32; 4]) -> Option<[f32; 4]> {
    let [x, y, z, w] = quaternion;
    let length = x.hypot(y).hypot(z);
    let axis = if length == 0. {
        [0.; 3]
    } else {
        [x / length, y / length, z / length]
    };
    let angle = 2. * length.atan2(w);
    let q = kq_format::mdl::Quat::from_axis_angle(axis, angle);
    ([q.x, q.y, q.z, q.w].map(f32::to_bits) == quaternion.map(f32::to_bits))
        .then_some([axis[0], axis[1], axis[2], angle])
}

struct Face {
    points: [usize; 3],
    uv: [usize; 3],
    group: u32,
    material: u32,
}

#[derive(Default)]
pub(super) struct StoredStatistics {
    min: Option<Position>,
    max: Option<Position>,
    radius: Option<f32>,
    mesh: MeshStatistics,
}

impl StoredStatistics {
    pub(super) fn read(&mut self, directive: &str, fields: &[&str]) -> Result<()> {
        match directive {
            "bmin" => self.min = Some(numbers(fields)?),
            "bmax" => self.max = Some(numbers(fields)?),
            "radius" => self.radius = Some(numbers::<1>(fields)?[0]),
            "average" => self.mesh.centroid = Some(numbers(fields)?),
            "area" => self.mesh.surface_area = Some(numbers::<1>(fields)?[0]),
            _ => unreachable!("unexpected stored statistics directive"),
        }
        Ok(())
    }

    fn bounds(&self, name: &str) -> Result<Option<ModelBounds>> {
        match (self.min, self.max, self.radius) {
            (None, None, None) => Ok(None),
            (Some(min), Some(max), Some(radius)) => Ok(Some(ModelBounds { min, max, radius })),
            _ => bail!("{name} needs bmin, bmax and radius to preserve stored bounds"),
        }
    }
}

#[derive(Default)]
struct Geometry {
    statistics: StoredStatistics,
    position: [f32; 3],
    orientation: Option<[f32; 4]>,
    controller_orientation: Option<[f32; 4]>,
    scale: Option<f32>,
    alpha: Option<f32>,
    self_illumination: Option<[f32; 3]>,
    header_appearance: MeshHeaderAppearance,
    positions: Vec<Position>,
    inline_vertices: Option<Vec<InlineVertex>>,
    index_count: Option<usize>,
    texcoords: Vec<[f32; 2]>,
    faces: Vec<Face>,
    texture: Option<String>,
    lightmap: Option<String>,
    lightmapped: Option<bool>,
    lightmap_texcoords: Option<Vec<[f32; 2]>>,
    lightmap_indices: Option<Vec<[usize; 3]>>,
    uv_animation: MeshUvAnimation,
    inverted_counter: Option<u32>,
    dangly: Option<DanglyInput>,
    skin: bool,
    lightsaber: Option<LightsaberInput>,
    weights: Option<Vec<kq_format::mdl::Weight>>,
}

#[derive(Default)]
struct LightsaberInput {
    vertices: Option<Vec<MeshVertex>>,
    sequence_counters: Option<[u32; 2]>,
}

pub(super) struct Lightsaber {
    pub(super) vertices: Vec<MeshVertex>,
    pub(super) sequence_counters: [u32; 2],
}

#[derive(Default)]
struct DanglyInput {
    displacement: Option<f32>,
    tightness: Option<f32>,
    period: Option<f32>,
    constraints: Option<Vec<f32>>,
}

pub(super) struct Dangly {
    pub(super) displacement: f32,
    pub(super) tightness: f32,
    pub(super) period: f32,
    pub(super) constraints: Vec<f32>,
}

impl DanglyInput {
    fn finish(self, source_vertices: usize) -> Result<Dangly> {
        let constraints = self.constraints.context("danglymesh needs constraints")?;
        ensure!(
            constraints.len() == source_vertices,
            "danglymesh needs one constraint per source vertex"
        );
        Ok(Dangly {
            displacement: self.displacement.context("danglymesh needs displacement")?,
            tightness: self.tightness.context("danglymesh needs tightness")?,
            period: self.period.context("danglymesh needs period")?,
            constraints,
        })
    }
}

pub(super) fn numbers<const N: usize>(fields: &[&str]) -> Result<[f32; N]> {
    ensure!(fields.len() == N, "expected {N} numbers");
    let mut result = [0.0_f32; N];
    for (value, field) in result.iter_mut().zip(fields) {
        *value = field.parse()?;
        ensure!(value.is_finite(), "expected a finite number");
    }
    Ok(result)
}

pub(super) fn read_uv_animation(
    animation: &mut MeshUvAnimation,
    key: &str,
    fields: &[&str],
) -> Result<()> {
    let [value] = numbers(fields)?;
    match key {
        "animateuv" => {
            ensure!(value == 0. || value == 1., "animateuv must be 0 or 1");
            animation.enabled = value == 1.;
        }
        "uvdirectionx" => animation.direction[0] = value,
        "uvdirectiony" => animation.direction[1] = value,
        "uvjitter" => animation.jitter = value,
        "uvjitterspeed" => animation.jitter_speed = value,
        _ => bail!("unknown UV animation field {key}"),
    }
    Ok(())
}

pub(super) fn write_inverted_counter(text: &mut String, node: &kq_format::mdl::Node) -> Result<()> {
    use std::fmt::Write;

    if let Some(kq_format::mdl::Property::Number(value)) = node.extras.get("inv_count") {
        ensure!(
            value.is_finite() && (0. ..=f64::from(u32::MAX)).contains(value) && value.fract() == 0.,
            "invalid inverted mesh counter"
        );
        writeln!(text, "  inv_count {}", *value as u32)?;
    }
    Ok(())
}

pub(super) fn write_uv_animation(text: &mut String, mesh: &kq_format::mdl::Mesh) -> Result<()> {
    use std::fmt::Write;

    if let Some(animation) = mesh.uv_animation {
        writeln!(text, "  animateuv {}", u8::from(animation.enabled))?;
        writeln!(text, "  uvdirectionx {}", animation.direction[0])?;
        writeln!(text, "  uvdirectiony {}", animation.direction[1])?;
        writeln!(text, "  uvjitter {}", animation.jitter)?;
        writeln!(text, "  uvjitterspeed {}", animation.jitter_speed)?;
    }
    Ok(())
}

pub(super) fn read_header_appearance(
    appearance: &mut MeshHeaderAppearance,
    key: &str,
    values: &[&str],
) -> Result<()> {
    match (key, values) {
        ("diffuse", values) => {
            let rgb = numbers(values)?;
            appearance.diffuse_rgb = (rgb != [1.; 3]).then_some(rgb);
        }
        ("ambient", values) => {
            let rgb = numbers(values)?;
            appearance.ambient_rgb = (rgb != [1.; 3]).then_some(rgb);
        }
        ("transparencyhint", [value]) => {
            let hint: u32 = value.parse()?;
            appearance.transparency_hint = (hint != 0).then_some(hint);
        }
        _ => bail!("invalid mesh header appearance directive {key}"),
    }
    Ok(())
}

pub(super) fn write_header_appearance(
    text: &mut String,
    mesh: &kq_format::mdl::Mesh,
) -> Result<()> {
    use std::fmt::Write;
    for (label, color) in [("diffuse", mesh.diffuse), ("ambient", mesh.ambient)] {
        if let Some(color) = color {
            if [color.x, color.y, color.z] != [1.; 3] {
                // The inspection model exposes the native BGR words.
                writeln!(text, "  {label} {} {} {}", color.z, color.y, color.x)?;
            }
        }
    }
    if mesh.transparencyhint != 0 {
        writeln!(text, "  transparencyhint {}", mesh.transparencyhint as u32)?;
    }
    Ok(())
}

pub(super) fn rows<'a, T>(
    lines: &mut impl Iterator<Item = (usize, Vec<&'a str>)>,
    count: &str,
    mut row: impl FnMut(&[&str]) -> Result<T>,
) -> Result<Vec<T>> {
    let count: u16 = count.parse().context("invalid table row count")?;
    (0..count)
        .map(|_| {
            let (line, fields) = lines.next().context("truncated table")?;
            row(&fields).with_context(|| format!("invalid table row on line {line}"))
        })
        .collect()
}

fn read_uv(values: &[&str]) -> Result<[f32; 2]> {
    match values {
        [_, _] => numbers(values),
        [_, _, depth] if numbers::<1>(&[*depth])? == [0.] => numbers(&values[..2]),
        _ => bail!("expected U and V with optional zero depth"),
    }
}

fn read_indices(values: &[&str]) -> Result<[usize; 3]> {
    let [a, b, c] = values else {
        bail!("expected three lightmap UV indices");
    };
    Ok([a.parse()?, b.parse()?, c.parse()?])
}

fn read_face(fields: &[&str], inline_uvs: bool) -> Result<Face> {
    let [a, b, c, group, u, v, w, material] = fields else {
        bail!("expected three vertex indices, smoothing group, three UV indices and a material ID");
    };
    let group: u32 = group.parse()?;
    ensure!(
        group == 0 || group.is_power_of_two(),
        "overlapping smoothing groups are unsupported"
    );
    let points = [a.parse()?, b.parse()?, c.parse()?];
    let uv = match [*u, *v, *w] {
        ["-1", "-1", "-1"] if inline_uvs => points,
        _ => [u.parse()?, v.parse()?, w.parse()?],
    };
    let material = material
        .parse::<u32>()
        .or_else(|_| material.parse::<i32>().map(|value| value as u32))?;
    Ok(Face {
        points,
        uv,
        group,
        material,
    })
}

pub(super) struct InlineVertex {
    pub position: Position,
    pub normal: Option<Position>,
    pub uv: [f32; 2],
    pub lightmap_uv: Option<[f32; 2]>,
}

pub(super) fn read_inline_vertex(fields: &[&str], index: usize) -> Result<InlineVertex> {
    let [id, properties @ ..] = fields else {
        bail!("expected an indexed vertex with a position and UV");
    };
    ensure!(
        id.parse::<usize>()? == index,
        "vertex indices must be sequential"
    );
    let (normal, uv, lightmap_uv) = match properties.len() {
        5 => (None, numbers(&properties[3..5])?, None),
        7 => (
            None,
            numbers(&properties[3..5])?,
            Some(numbers(&properties[5..])?),
        ),
        8 => (
            Some(numbers(&properties[3..6])?),
            numbers(&properties[6..8])?,
            None,
        ),
        10 => (
            Some(numbers(&properties[3..6])?),
            numbers(&properties[6..8])?,
            Some(numbers(&properties[8..])?),
        ),
        _ => bail!("expected a position, optional normal, diffuse UV and optional lightmap UV"),
    };
    Ok(InlineVertex {
        position: numbers(&properties[..3])?,
        normal,
        uv,
        lightmap_uv,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Header,
    Geometry,
    Root,
    Mesh,
    EndGeometry,
    Done,
}

pub(super) fn parse(text: &str) -> Result<StaticMesh> {
    let TileAscii {
        meshes,
        mesh_transforms,
        mesh_controller_orientations,
        mesh_appearance,
        mesh_header_appearances,
        face_materials,
        dangly,
        skins,
        uv_animations,
        inverted_counters,
        animations,
        header,
        supermodel,
        collision,
        lights,
        emitters,
        references,
        groups,
        attachments,
        ..
    } = parse_tile(text)?;
    ensure!(
        animations.is_empty(),
        "static ASCII requires an unanimated model"
    );
    ensure!(
        header == AsciiHeader::default() && supermodel.is_none(),
        "mesh-only ASCII import requires default model header settings"
    );
    ensure!(
        collision.is_none()
            && dangly.is_empty()
            && skins.is_empty()
            && uv_animations.is_empty()
            && inverted_counters.iter().all(|(_, value)| *value == 98)
            && lights.is_empty()
            && emitters.is_empty()
            && references.is_empty()
            && groups.is_empty()
            && attachments.is_empty()
            && mesh_transforms.is_empty()
            && mesh_controller_orientations.is_empty()
            && mesh_appearance.is_empty()
            && mesh_header_appearances.is_empty()
            && face_materials.is_empty(),
        "mesh-only ASCII import requires a single direct render mesh"
    );
    let [(_, mesh)] =
        <[_; 1]>::try_from(meshes).map_err(|_| anyhow::anyhow!("expected exactly one mesh"))?;
    Ok(mesh)
}

pub(super) type NamedMesh = (String, StaticMesh);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct AsciiHeader {
    pub settings: TileSettings,
    pub class: ModelClassification,
    pub subclass: u8,
}

pub(super) struct TileAscii {
    pub name: String,
    model_statistics: StoredStatistics,
    mesh_statistics: Vec<(String, StoredStatistics)>,
    pub supermodel: Option<String>,
    pub meshes: Vec<NamedMesh>,
    pub mesh_transforms: Vec<odyssey_formats::mdl::TileMeshTransform>,
    pub mesh_controller_orientations: Vec<(String, [f32; 4])>,
    pub mesh_appearance: Vec<TileMeshAppearance>,
    pub mesh_header_appearances: Vec<(String, MeshHeaderAppearance)>,
    pub face_materials: Vec<(usize, Vec<u32>)>,
    pub dangly: Vec<(usize, Dangly)>,
    pub skins: Vec<(usize, Vec<kq_format::mdl::Weight>)>,
    pub lightsabers: Vec<(usize, Lightsaber)>,
    pub uv_animations: Vec<(usize, MeshUvAnimation)>,
    pub inverted_counters: Vec<(String, u32)>,
    pub collision: Option<super::collision::Collision>,
    pub lights: Vec<super::light::LightSource>,
    pub emitters: Vec<super::emitter::EmitterSource>,
    pub references: Vec<super::hierarchy::ReferenceSource>,
    pub animations: Vec<super::animation::Clip>,
    pub header: AsciiHeader,
    pub groups: Vec<super::hierarchy::Group>,
    pub attachments: Vec<(String, String)>,
}

impl TileAscii {
    pub(super) fn apply_stored_statistics(&self, mdl: &mut [u8]) -> Result<()> {
        let meshes = self
            .mesh_statistics
            .iter()
            .map(|(name, stats)| (name.as_str(), stats))
            .chain(
                self.collision
                    .iter()
                    .map(|node| (node.name.as_str(), &node.statistics)),
            );
        let mut bounds = Vec::new();
        let mut statistics = Vec::new();
        for (name, values) in meshes {
            if let Some(value) = values.bounds(name)? {
                bounds.push((name, value));
            }
            if values.mesh != MeshStatistics::default() {
                statistics.push((name, values.mesh));
            }
        }
        let model_bounds = self.model_statistics.bounds(&self.name)?;
        if model_bounds.is_some() || !bounds.is_empty() {
            set_pc_model_bounds(mdl, model_bounds, &bounds)?;
        }
        set_pc_model_mesh_statistics(mdl, &statistics)?;
        Ok(())
    }
}

pub(super) fn parse_tile(text: &str) -> Result<TileAscii> {
    parse_tile_geometry(text, false)
}

fn parse_tile_geometry(text: &str, allow_empty_render_mesh: bool) -> Result<TileAscii> {
    let mut lines = text
        .trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let fields: Vec<_> = line.split('#').next()?.split_whitespace().collect();
            (!fields.is_empty()).then_some((i + 1, fields))
        })
        .peekable();

    let mut name = None;
    let mut supermodel = None;
    let mut supermodel_seen = false;
    let mut root_seen = false;
    let mut mesh_name = None;
    let mut mesh_parent = None;
    let mut groups = Vec::new();
    let mut attachments = Vec::new();
    let mut meshes = Vec::new();
    let mut collision = None;
    let mut lights = Vec::new();
    let mut emitters = Vec::new();
    let mut references = Vec::new();
    let mut inline_vertices = false;
    let mut animations = Vec::new();
    let mut header = AsciiHeader::default();
    let mut model_statistics = StoredStatistics::default();
    let mut subclass = None;
    let mut compress_quaternions = None;
    let mut section = Section::Header;
    let mut seen = HashSet::new();
    let mut braced_node = false;
    let mut geometry = Geometry::default();
    while let Some((line, fields)) = lines.next() {
        let key = match fields[0].to_ascii_lowercase().as_str() {
            "bitmap2" => "lightmap".to_owned(),
            "lightmaptverts" => "tverts1".to_owned(),
            key => key.to_owned(),
        };
        let args = &fields[1..];
        let mut parse_line = || -> Result<()> {
            if matches!(section, Section::Root | Section::Mesh) {
                let directive = if section == Section::Mesh && key == "orientationquat" {
                    "orientation".to_owned()
                } else {
                    key.clone()
                };
                ensure!(seen.insert(directive), "duplicate directive {key}");
            }
            match (section, key.as_str(), args) {
                (Section::Header, "newmodel", [value]) if name.is_none() => name = Some(*value),
                (Section::Header, "filedependancy" | "filedependency", [_, "NULL.mlk"]) => {}
                (Section::Header, "setsupermodel", [model, parent]) if name == Some(*model) => {
                    ensure!(!supermodel_seen, "duplicate directive {key}");
                    supermodel_seen = true;
                    supermodel = (!parent.eq_ignore_ascii_case("null")).then(|| (*parent).into());
                }
                (Section::Header, "classification", [kind]) => {
                    ensure!(seen.insert(key.clone()), "duplicate directive {key}");
                    header.class = ModelClassification::parse(kind)
                        .context("unknown Odyssey model classification")?;
                }
                (Section::Header, "classification_unk1", [value]) => {
                    ensure!(subclass.is_none(), "duplicate directive {key}");
                    subclass = Some(
                        value
                            .parse()
                            .context("expected a byte for classification_unk1")?,
                    );
                }
                (Section::Header, "compress_quaternions", [value @ ("0" | "1")])
                    if compress_quaternions.is_none() =>
                {
                    compress_quaternions = Some(*value == "1")
                }
                (Section::Header, "ignorefog", [value @ ("0" | "1")]) => {
                    ensure!(seen.insert(key.clone()), "duplicate directive {key}");
                    header.settings.affected_by_fog = *value == "0";
                }
                (Section::Header, "setanimationscale", values) => {
                    ensure!(seen.insert(key.clone()), "duplicate directive {key}");
                    let [scale] = numbers(values)?;
                    header.settings.animation_scale = scale;
                }
                (Section::Header, "beginmodelgeom", [model]) if name == Some(*model) => {
                    section = Section::Geometry;
                }
                (Section::Geometry, "node", [kind, node])
                    if kind.eq_ignore_ascii_case("dummy") && !root_seen && name == Some(*node) =>
                {
                    root_seen = true;
                    seen.clear();
                    section = Section::Root;
                }
                (Section::Geometry, "node", [kind, node])
                    if kind.eq_ignore_ascii_case("dummy") && root_seen =>
                {
                    groups.push(super::hierarchy::read(node, &mut lines)?);
                }
                (Section::Geometry, "node", [kind, mesh])
                    if root_seen
                        && (kind.eq_ignore_ascii_case("trimesh")
                            || kind.eq_ignore_ascii_case("danglymesh")
                            || kind.eq_ignore_ascii_case("skin")
                            || kind.eq_ignore_ascii_case("lightsaber")) =>
                {
                    mesh_name = Some(*mesh);
                    geometry.skin = kind.eq_ignore_ascii_case("skin");
                    if kind.eq_ignore_ascii_case("lightsaber") {
                        geometry.lightsaber = Some(LightsaberInput::default());
                    }
                    if kind.eq_ignore_ascii_case("danglymesh") {
                        geometry.dangly = Some(DanglyInput::default());
                    }
                    seen.clear();
                    section = Section::Mesh;
                }
                (Section::Geometry, "node", [kind, node])
                    if kind.eq_ignore_ascii_case("aabb") && root_seen =>
                {
                    ensure!(collision.is_none(), "a tile may contain one AABB node");
                    collision = Some(super::collision::read(
                        node,
                        name.context("missing model name")?,
                        &mut lines,
                    )?);
                }
                (Section::Geometry, "node", [kind, node])
                    if kind.eq_ignore_ascii_case("light") && root_seen =>
                {
                    let (parent, light) = super::light::read(node, &mut lines, false)?;
                    if !parent.eq_ignore_ascii_case(name.context("missing model name")?) {
                        attachments.push(((*node).to_owned(), parent));
                    }
                    lights.push(light);
                }
                (Section::Geometry, "node", [kind, node])
                    if kind.eq_ignore_ascii_case("emitter") && root_seen =>
                {
                    let (parent, emitter) = super::emitter::read(node, &mut lines)?;
                    if !parent.eq_ignore_ascii_case(name.context("missing model name")?) {
                        attachments.push(((*node).to_owned(), parent));
                    }
                    emitters.push(emitter);
                }
                (Section::Geometry, "node", [kind, node])
                    if kind.eq_ignore_ascii_case("reference") && root_seen =>
                {
                    let reference = super::hierarchy::read_reference(node, &mut lines)?;
                    if !reference
                        .parent()
                        .eq_ignore_ascii_case(name.context("missing model name")?)
                    {
                        attachments.push(((*node).to_owned(), reference.parent().to_owned()));
                    }
                    references.push(reference);
                }
                (Section::Root | Section::Mesh, "{", []) if seen.len() == 1 => {
                    braced_node = true;
                }
                (Section::Root, "parent", [parent]) if parent.eq_ignore_ascii_case("null") => {}
                (Section::Mesh, "parent", [parent]) => mesh_parent = Some(*parent),
                (Section::Root, "position", values) if numbers::<3>(values)? == [0.; 3] => {}
                (Section::Mesh, "position", values) => geometry.position = numbers(values)?,
                (Section::Mesh, "alpha", values) => {
                    let [alpha] = numbers(values)?;
                    geometry.alpha = Some(alpha);
                }
                (Section::Mesh, "selfillumcolor", values) => {
                    geometry.self_illumination = Some(numbers(values)?);
                }
                (Section::Mesh, "scale", values) => {
                    let [scale] = numbers(values)?;
                    geometry.scale = Some(scale);
                }
                (Section::Mesh, "controllerorientationquat", values) => {
                    geometry.controller_orientation = Some(numbers(values)?);
                }
                (Section::Mesh, "orientationquat", values) => {
                    geometry.orientation = Some(numbers(values)?);
                }
                (Section::Mesh, "orientation", values) => {
                    let [x, y, z, w] = numbers(values)?;
                    if braced_node {
                        geometry.orientation = Some([x, y, z, w]);
                    } else if w != 0. {
                        let length = x.hypot(y).hypot(z);
                        ensure!(
                            length.is_finite() && length > 0.,
                            "mesh rotation needs a finite, nonzero axis"
                        );
                        let q = kq_format::mdl::Quat::from_axis_angle([x, y, z], w);
                        geometry.orientation = Some([q.x, q.y, q.z, q.w]);
                    }
                }
                (Section::Root, "orientation", values) => {
                    let rotation = numbers::<4>(values)?;
                    let identity = if braced_node {
                        rotation == [0., 0., 0., 1.] || rotation == [0., 0., 0., -1.]
                    } else {
                        rotation[3] == 0.
                    };
                    ensure!(identity, "tile root must use identity orientation");
                }
                (Section::Root | Section::Mesh, "endnode" | "}", [])
                    if (key == "}") == braced_node =>
                {
                    ensure!(seen.contains("parent"), "node needs a parent directive");
                    if section == Section::Mesh {
                        inline_vertices = geometry.inline_vertices.is_some();
                        let mesh = mesh_name.take().context("missing mesh node name")?;
                        let parent = mesh_parent.take().context("missing mesh parent")?;
                        if !parent.eq_ignore_ascii_case(name.context("missing model name")?) {
                            attachments.push((mesh.to_owned(), parent.to_owned()));
                        }
                        meshes.push((mesh.to_owned(), std::mem::take(&mut geometry)));
                    }
                    braced_node = false;
                    section = Section::Geometry;
                }
                (Section::Geometry, "bmin" | "bmax" | "radius" | "average" | "area", values) => {
                    model_statistics.read(&key, values)?;
                }
                (Section::Mesh, "bmin" | "bmax" | "radius" | "average" | "area", values) => {
                    geometry.statistics.read(&key, values)?;
                }
                (Section::Mesh, "ambient" | "diffuse" | "transparencyhint", values) => {
                    read_header_appearance(&mut geometry.header_appearance, &key, values)?;
                }
                (Section::Mesh, "wirecolor", values) if numbers::<3>(values)? == [1.; 3] => {}
                (Section::Mesh, "specular", values) if numbers::<3>(values)? == [0.; 3] => {}
                (Section::Mesh, "render", ["1"]) => {}
                (Section::Mesh, "inv_count", [value]) if geometry.lightsaber.is_none() => {
                    ensure!(
                        geometry.inverted_counter.replace(value.parse()?).is_none(),
                        "duplicate mesh inverted counter"
                    );
                }
                (Section::Mesh, "inv_count", [first, second]) => {
                    let blade = geometry
                        .lightsaber
                        .as_mut()
                        .context("two inv_count values require a lightsaber node")?;
                    blade.sequence_counters = Some([first.parse()?, second.parse()?]);
                }
                (Section::Mesh, "saber_verts", [count]) => {
                    let blade = geometry
                        .lightsaber
                        .as_mut()
                        .context("saber_verts requires a lightsaber node")?;
                    ensure!(
                        count.parse::<usize>()? == odyssey_formats::mdl::LIGHTSABER_VERTEX_COUNT,
                        "expected 176 dedicated blade vertices"
                    );
                    blade.vertices = Some(rows(&mut lines, count, |fields| {
                        let [x, y, z, nx, ny, nz, u, v] = numbers(fields)?;
                        Ok(MeshVertex {
                            position: [x, y, z],
                            normal: [nx, ny, nz],
                            uv: [u, v],
                        })
                    })?);
                }
                (
                    Section::Mesh,
                    "shadow"
                    | "beaming"
                    | "rotatetexture"
                    | "backgroundgeometry"
                    | "m_bisbackgroundgeometry"
                    | "tangentspace"
                    | "dirt_enabled"
                    | "dirt_texture"
                    | "dirt_worldspace"
                    | "hologram_donotdraw"
                    | "shininess",
                    values,
                ) if numbers::<1>(values)? == [0.] => {}
                (
                    Section::Mesh,
                    "animateuv" | "uvdirectionx" | "uvdirectiony" | "uvjitter" | "uvjitterspeed",
                    values,
                ) => read_uv_animation(&mut geometry.uv_animation, &key, values)?,
                (Section::Mesh, "bitmap", [value]) if !value.eq_ignore_ascii_case("null") => {
                    geometry.texture = Some((*value).into());
                }
                (Section::Mesh, "verts", [count]) if braced_node => {
                    let mut index = 0;
                    geometry.inline_vertices = Some(rows(&mut lines, count, |fields| {
                        let vertex = read_inline_vertex(fields, index)?;
                        index += 1;
                        Ok(vertex)
                    })?);
                }
                (Section::Mesh, "verts", [count]) => {
                    geometry.positions = rows(&mut lines, count, numbers::<3>)?
                }
                (Section::Mesh, "lightmap", [value]) => {
                    geometry.lightmap =
                        (!value.eq_ignore_ascii_case("null")).then(|| (*value).into());
                }
                (Section::Mesh, "lightmapped", values) => {
                    let [value] = numbers(values)?;
                    ensure!(value == 0. || value == 1., "lightmapped must be 0 or 1");
                    geometry.lightmapped = Some(value == 1.);
                }
                (Section::Mesh, "tverts", [count]) => {
                    geometry.texcoords = rows(&mut lines, count, read_uv)?;
                }
                (Section::Mesh, "tverts1", [count]) => {
                    geometry.lightmap_texcoords = Some(rows(&mut lines, count, read_uv)?);
                }
                (Section::Mesh, "texindices1", [count]) => {
                    geometry.lightmap_indices = Some(rows(&mut lines, count, read_indices)?);
                }
                (Section::Mesh, "faces", [count]) => {
                    geometry.faces = rows(&mut lines, count, |row| read_face(row, braced_node))?;
                }
                (Section::Mesh, "displacement" | "tightness" | "period", values) => {
                    let deform = geometry
                        .dangly
                        .as_mut()
                        .context("deformation requires a danglymesh node")?;
                    let [value] = numbers(values)?;
                    match key.as_str() {
                        "displacement" => deform.displacement = Some(value),
                        "tightness" => deform.tightness = Some(value),
                        _ => deform.period = Some(value),
                    }
                }
                (Section::Mesh, "constraints", [count]) => {
                    let deform = geometry
                        .dangly
                        .as_mut()
                        .context("constraints require a danglymesh node")?;
                    deform.constraints = Some(rows(&mut lines, count, |row| {
                        let [value] = numbers(row)?;
                        Ok(value)
                    })?);
                }
                (Section::Mesh, "weights", [count]) if geometry.skin => {
                    geometry.weights = Some(rows(&mut lines, count, |row| {
                        ensure!(
                            matches!(row.len(), 2 | 4 | 6 | 8),
                            "skin weights require one to four bone and weight pairs"
                        );
                        let influences = row
                            .chunks_exact(2)
                            .map(|pair| {
                                let [weight] = numbers(&pair[1..])?;
                                Ok((pair[0].to_owned(), weight))
                            })
                            .collect::<Result<_>>()?;
                        Ok(kq_format::mdl::Weight { influences })
                    })?);
                }
                (Section::Mesh, "indices_counts", [count]) if braced_node => {
                    geometry.index_count = Some(count.parse()?);
                }
                (Section::Mesh, "indices_offsets", [offset]) if braced_node => {
                    // This is an address in the source binary. The encoder lays out a new buffer.
                    offset.parse::<u32>()?;
                }
                (Section::Mesh, "indices_offsets_count", ["1"]) if braced_node => {}
                (Section::Geometry, "endmodelgeom", [model])
                    if (!meshes.is_empty()
                        || collision.is_some()
                        || !lights.is_empty()
                        || !emitters.is_empty()
                        || !references.is_empty()
                        || !groups.is_empty())
                        && name == Some(*model) =>
                {
                    section = Section::EndGeometry;
                }
                (Section::EndGeometry, "newanim", [label, model]) if name == Some(*model) => {
                    let attached_parent = |name: &str| {
                        attachments
                            .iter()
                            .find(|(node, _)| node.eq_ignore_ascii_case(name))
                            .map_or(*model, |(_, parent)| parent.as_str())
                    };
                    use super::animation::AnimationTarget;
                    use kq_format::mdl::NodeKind;
                    let geometry: Vec<_> = std::iter::once(AnimationTarget {
                        name: model,
                        parent: "NULL",
                        kind: NodeKind::Dummy,
                        inline_render_mesh: false,
                    })
                    .chain(groups.iter().map(|group| {
                        let group = group.as_wire();
                        AnimationTarget {
                            name: group.name,
                            parent: group.parent,
                            kind: NodeKind::Dummy,
                            inline_render_mesh: false,
                        }
                    }))
                    .chain(meshes.iter().map(|(name, geometry)| AnimationTarget {
                        name,
                        parent: attached_parent(name),
                        kind: NodeKind::Trimesh,
                        inline_render_mesh: geometry.inline_vertices.is_some(),
                    }))
                    .chain(
                        lights
                            .iter()
                            .map(|node| (node.name.as_str(), NodeKind::Light))
                            .chain(
                                emitters
                                    .iter()
                                    .map(|node| (node.name.as_str(), NodeKind::Emitter)),
                            )
                            .map(|(name, kind)| AnimationTarget {
                                name,
                                parent: attached_parent(name),
                                kind,
                                inline_render_mesh: false,
                            }),
                    )
                    .chain(references.iter().map(|reference| AnimationTarget {
                        name: reference.as_wire().node_name,
                        parent: reference.parent(),
                        kind: NodeKind::Reference,
                        inline_render_mesh: false,
                    }))
                    .collect();
                    animations.push(super::animation::read_clip(
                        &mut lines,
                        label,
                        model,
                        &geometry,
                        inline_vertices,
                        compress_quaternions.unwrap_or(false),
                    )?);
                }
                (Section::EndGeometry, "donemodel", [model]) if name == Some(*model) => {
                    section = Section::Done
                }
                _ => bail!(
                    "unsupported tile model directive or value: {}",
                    fields.join(" ")
                ),
            }
            Ok(())
        };
        parse_line().with_context(|| format!("ASCII MDL line {line}"))?;
    }
    ensure!(section == Section::Done, "incomplete static model geometry");
    let name = name.context("missing model name")?;
    let mut encoded_meshes = Vec::with_capacity(meshes.len());
    let mut mesh_transforms = Vec::new();
    let mut mesh_controller_orientations = Vec::new();
    let mut mesh_appearance = Vec::new();
    let mut mesh_header_appearances = Vec::new();
    let mut face_materials = Vec::new();
    let mut deformations = Vec::new();
    let mut skins = Vec::new();
    let mut lightsabers = Vec::new();
    let mut uv_animations = Vec::new();
    let mut inverted_counters = Vec::new();
    let mut mesh_statistics = Vec::with_capacity(meshes.len());
    for (index, (node, mut geometry)) in meshes.into_iter().enumerate() {
        if let Some(blade) = geometry.lightsaber.take() {
            ensure!(
                geometry.inline_vertices.as_ref().is_some_and(|vertices| {
                    vertices.len() == odyssey_formats::mdl::LIGHTSABER_VERTEX_COUNT
                        && vertices.iter().all(|vertex| vertex.normal.is_some())
                }),
                "lightsaber base mesh needs 176 inline vertices with normals"
            );
            ensure!(
                header.class == ModelClassification::Lightsaber,
                "lightsaber nodes require classification Lightsaber"
            );
            lightsabers.push((
                index,
                Lightsaber {
                    vertices: blade
                        .vertices
                        .context("lightsaber needs a saber_verts table")?,
                    sequence_counters: blade
                        .sequence_counters
                        .context("lightsaber needs two inv_count values")?,
                },
            ));
        }
        let orientation = geometry.orientation.unwrap_or([0., 0., 0., 1.]);
        if let Some(controller) = geometry.controller_orientation {
            mesh_controller_orientations.push((node.clone(), controller));
        }
        if geometry.scale.is_some()
            || geometry.controller_orientation.is_some()
            || has_mesh_transform(geometry.position, orientation)
        {
            mesh_transforms.push(odyssey_formats::mdl::TileMeshTransform {
                mesh_index: index,
                position: geometry.position,
                orientation,
                scale: geometry.scale,
            });
        }
        if geometry.alpha.is_some() || geometry.self_illumination.is_some() {
            mesh_appearance.push(TileMeshAppearance {
                mesh_index: index,
                alpha: geometry.alpha,
                self_illumination: geometry.self_illumination,
            });
        }
        if geometry.header_appearance != MeshHeaderAppearance::default() {
            mesh_header_appearances.push((node.clone(), geometry.header_appearance));
        }
        if let Some(counter) = geometry.inverted_counter {
            inverted_counters.push((node.clone(), counter));
        }
        let uv = geometry.uv_animation;
        if uv.enabled
            || [uv.direction[0], uv.direction[1], uv.jitter, uv.jitter_speed]
                .iter()
                .any(|value| value.to_bits() != 0)
        {
            uv_animations.push((index, uv));
        }
        if geometry.faces.iter().any(|face| face.material != 1) {
            face_materials.push((
                index,
                geometry.faces.iter().map(|face| face.material).collect(),
            ));
        }
        mesh_statistics.push((node.clone(), std::mem::take(&mut geometry.statistics)));
        let (mesh, deformation) = geometry.into_mesh(name, allow_empty_render_mesh)?;
        encoded_meshes.push((node, mesh));
        match deformation {
            Some(Deformation::Dangly(dangly)) => deformations.push((index, dangly)),
            Some(Deformation::Skin(weights)) => skins.push((index, weights)),
            None => {}
        }
    }
    if let Some(collision) = &collision {
        if let Some(counter) = collision.inverted_counter {
            inverted_counters.push((collision.name.clone(), counter));
        }
        mesh_transforms.extend(collision.transform(encoded_meshes.len()));
        mesh_appearance.extend(collision.appearance(encoded_meshes.len()));
    }
    header.subclass = subclass.unwrap_or_else(|| header.class.default_subclass());
    Ok(TileAscii {
        name: name.into(),
        model_statistics,
        mesh_statistics,
        supermodel,
        meshes: encoded_meshes,
        mesh_transforms,
        mesh_controller_orientations,
        mesh_appearance,
        mesh_header_appearances,
        face_materials,
        dangly: deformations,
        skins,
        lightsabers,
        uv_animations,
        inverted_counters,
        collision,
        lights,
        emitters,
        references,
        animations,
        header,
        groups,
        attachments,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Smoothing {
    Face(usize),
    Group(u32),
}

enum Deformation {
    Dangly(Dangly),
    Skin(Vec<kq_format::mdl::Weight>),
}

#[derive(Debug, thiserror::Error)]
#[error("smoothing group normals cancel at vertex {0}")]
struct CancelledSmoothingNormal(usize);

impl Geometry {
    fn into_mesh(
        mut self,
        name: &str,
        allow_empty_render_mesh: bool,
    ) -> Result<(StaticMesh, Option<Deformation>)> {
        let source_vertices = self
            .inline_vertices
            .as_ref()
            .map_or(self.positions.len(), Vec::len);
        let mut deformation = if self.skin {
            let weights = self.weights.take().context("skin needs weights")?;
            ensure!(
                weights.len() == source_vertices,
                "skin needs one weight row per source vertex"
            );
            Some(Deformation::Skin(weights))
        } else {
            self.dangly
                .take()
                .map(|deform| deform.finish(source_vertices).map(Deformation::Dangly))
                .transpose()?
        };
        let texture = self.texture.context("missing diffuse texture")?;
        let empty_render_mesh = allow_empty_render_mesh
            && deformation.is_none()
            && self.lightsaber.is_none()
            && self.lightmap.is_none()
            && source_vertices == 0;
        ensure!(
            !self.faces.is_empty() || empty_render_mesh,
            "missing triangle faces"
        );
        if let Some(lightmapped) = self.lightmapped {
            ensure!(
                lightmapped == self.lightmap.is_some(),
                "lightmapped flag disagrees with the lightmap texture"
            );
        }
        if let Some(vertices) = self.inline_vertices {
            ensure!(
                self.texcoords.is_empty()
                    && self.lightmap_texcoords.is_none()
                    && self.lightmap_indices.is_none(),
                "inline tile vertices cannot use separate UV tables"
            );
            let has_lightmap = self.lightmap.is_some();
            ensure!(
                vertices.iter().all(|v| v.lightmap_uv.is_some() == has_lightmap),
                "a lightmap texture and inline lightmap UVs on every vertex must be supplied together"
            );
            ensure!(
                self.index_count
                    .is_none_or(|count| count == self.faces.len() * 3),
                "triangle count disagrees with the single index buffer"
            );
            let triangles = self
                .faces
                .iter()
                .map(|face| {
                    ensure!(
                        face.uv == face.points,
                        "inline UVs must follow the position indices"
                    );
                    ensure!(
                        face.points.iter().all(|&i| i < vertices.len()),
                        "face references a missing inline vertex"
                    );
                    Ok(face.points.map(|i| i as u16))
                })
                .collect::<Result<_>>()?;
            if vertices.iter().any(|vertex| vertex.normal.is_some()) {
                let vertices_with_normals = vertices
                    .iter()
                    .map(|vertex| {
                        Ok(MeshVertex {
                            position: vertex.position,
                            normal: vertex.normal.context(
                                "inline vertices must all supply normals or all omit them",
                            )?,
                            uv: vertex.uv,
                        })
                    })
                    .collect::<Result<_>>()?;
                let lightmap = self.lightmap.map(|texture| MeshLightmap {
                    texture,
                    coordinates: vertices.iter().filter_map(|v| v.lightmap_uv).collect(),
                });
                return Ok((
                    StaticMesh {
                        name: name.into(),
                        texture,
                        vertices: vertices_with_normals,
                        triangles,
                        lightmap,
                    },
                    deformation,
                ));
            }
            self.positions = vertices.iter().map(|vertex| vertex.position).collect();
            self.texcoords = vertices.iter().map(|vertex| vertex.uv).collect();
            if has_lightmap {
                self.lightmap_texcoords =
                    Some(vertices.iter().filter_map(|v| v.lightmap_uv).collect());
            }
        }
        ensure!(
            self.lightmap.is_some() == self.lightmap_texcoords.is_some(),
            "lightmap texture and tverts1 must be supplied together"
        );
        if let Some(indices) = &self.lightmap_indices {
            ensure!(
                self.lightmap.is_some() && indices.len() == self.faces.len(),
                "texindices1 requires one row per face and a lightmap"
            );
        }
        let mut normals = HashMap::<_, [f64; 3]>::new();
        let corner_key = |index, face: &Face, corner| {
            let smooth = if face.group == 0 {
                Smoothing::Face(index)
            } else {
                Smoothing::Group(face.group)
            };
            (face.points[corner], smooth)
        };
        for (index, face) in self.faces.iter().enumerate() {
            ensure!(
                face.points.iter().all(|&i| i < self.positions.len()),
                "face {index} references a missing vertex"
            );
            ensure!(
                face.uv.iter().all(|&i| i < self.texcoords.len()),
                "face {index} references a missing UV"
            );
            let [a, b, c] = face.points.map(|i| self.positions[i].map(f64::from));
            let [x, y, z] = std::array::from_fn(|i| b[i] - a[i]);
            let [u, v, w] = std::array::from_fn(|i| c[i] - a[i]);
            let cross = [y * w - z * v, z * u - x * w, x * v - y * u];
            ensure!(cross != [0.; 3], "face {index} has zero area");
            for corner in 0..3 {
                let sum = normals.entry(corner_key(index, face, corner)).or_default();
                for (value, delta) in sum.iter_mut().zip(cross) {
                    *value += delta;
                }
            }
        }
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        let mut lightmap_uvs = Vec::new();
        let mut positions = Vec::new();
        let mut indices = HashMap::new();
        for (index, face) in self.faces.iter().enumerate() {
            let mut triangle = [0; 3];
            for (corner, dst) in triangle.iter_mut().enumerate() {
                let key = corner_key(index, face, corner);
                let uv = face.uv[corner];
                let lightmap_uv = self
                    .lightmap_texcoords
                    .as_ref()
                    .map(|coords| {
                        let uv = self
                            .lightmap_indices
                            .as_ref()
                            .map_or(uv, |rows| rows[index][corner]);
                        let coords = coords.get(uv).copied().with_context(|| {
                            format!("face {index} references a missing lightmap UV")
                        })?;
                        Ok::<_, anyhow::Error>((uv, coords))
                    })
                    .transpose()?;
                let entry = indices.entry((key, uv, lightmap_uv.map(|(index, _)| index)));
                let vertex = match entry {
                    std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        let vertex = u16::try_from(vertices.len())
                            .context("too many vertices after splitting UV seams and hard edges")?;
                        let [x, y, z] = normals[&key];
                        let length = x.hypot(y).hypot(z);
                        if length == 0. {
                            return Err(CancelledSmoothingNormal(key.0).into());
                        }
                        positions.push(key.0);
                        if let Some((_, coords)) = lightmap_uv {
                            lightmap_uvs.push(coords);
                        }
                        vertices.push(MeshVertex {
                            position: self.positions[key.0],
                            normal: [x, y, z].map(|axis| (axis / length) as f32),
                            uv: self.texcoords[uv],
                        });
                        *entry.insert(vertex)
                    }
                };
                *dst = vertex;
            }
            triangles.push(triangle);
        }
        // Keep the source index order when every original vertex survives
        // with one UV/normal. Seam-split meshes retain encounter order.
        if vertices.len() == self.positions.len()
            && positions.iter().copied().collect::<HashSet<_>>().len() == positions.len()
        {
            for triangle in &mut triangles {
                *triangle = triangle.map(|index| positions[usize::from(index)] as u16);
            }
            if self.lightmap.is_some() {
                let mut ordered = vec![[0.; 2]; lightmap_uvs.len()];
                for (index, uv) in positions.iter().copied().zip(lightmap_uvs) {
                    ordered[index] = uv;
                }
                lightmap_uvs = ordered;
            }
            let mut indexed: Vec<_> = positions.into_iter().zip(vertices).collect();
            indexed.sort_unstable_by_key(|(position, _)| *position);
            vertices = indexed.into_iter().map(|(_, vertex)| vertex).collect();
        } else if let Some(deformation) = &mut deformation {
            match deformation {
                Deformation::Dangly(dangly) => {
                    dangly.constraints = positions
                        .iter()
                        .map(|&index| dangly.constraints[index])
                        .collect();
                }
                Deformation::Skin(weights) => {
                    *weights = positions
                        .iter()
                        .map(|&index| weights[index].clone())
                        .collect();
                }
            }
        }
        Ok((
            StaticMesh {
                name: name.into(),
                texture,
                vertices,
                triangles,
                lightmap: self.lightmap.map(|texture| MeshLightmap {
                    texture,
                    coordinates: lightmap_uvs,
                }),
            },
            deformation,
        ))
    }
}

/// Build a flat tile projection and check it with the same compiler that
/// consumes it. A structural match alone cannot verify every binary field.
pub(super) fn export(
    mdl: &[u8],
    mdx: &[u8],
    path: &std::path::Path,
    allow_animations: bool,
    pykotor: bool,
) -> Result<String> {
    export_with_supermodel(mdl, mdx, path, allow_animations, pykotor, None)
}

pub(super) fn export_with_supermodel(
    mdl: &[u8],
    mdx: &[u8],
    path: &std::path::Path,
    allow_animations: bool,
    pykotor: bool,
    parent: Option<&[u8]>,
) -> Result<String> {
    use kq_format::mdl::{self, NodeKind};
    ensure!(mdl::sniff_binary(mdl), "expected a PC binary MDL");
    let (model, packed) = mdl::read_with_packed_orientations(mdl, mdx, path)?;
    ensure!(
        !pykotor || packed.is_empty(),
        "compressed orientations require native mdl-ascii for an exact export"
    );
    let game = kq_index::Game::parse(&model.game).context("unknown model edition")?;
    let root = model.root.as_deref().context("model has no root node")?;
    let header = decoded_header(&model)?;
    ensure!(
        allow_animations || model.animations.is_empty(),
        "static ASCII export requires an unanimated model"
    );
    let supermodel = if model.supermodel.is_empty() || model.supermodel.eq_ignore_ascii_case("null")
    {
        ensure!(parent.is_none(), "the model does not name a supermodel");
        "NULL"
    } else {
        ensure!(
            parent.is_some(),
            "supply the binary parent {}.mdl with --supermodel",
            model.supermodel
        );
        &model.supermodel
    };
    let header_text = model_header(&model.name, supermodel, header);
    let matches_input = |text: &str| -> Result<bool> {
        let compiled = super::encode_tile_with_supermodel(game, &parse_tile(text)?, parent, None)?;
        Ok(compiled.mdl == mdl && compiled.mdx == mdx)
    };
    let animations = super::animation::project_clips(&model, &root.children, &packed)?;
    let flat = verified_flat_projection(
        &model.name,
        root,
        &animations,
        &header_text,
        pykotor,
        &matches_input,
    );
    if flat.is_ok() || pykotor || root.kind != NodeKind::Dummy || root.children.is_empty() {
        return flat;
    }
    if let Ok(text) = project_tile(
        &model.name,
        &root.children,
        &animations,
        header_text,
        false,
        VertexProjectionMode::Stored,
    ) {
        if matches!(matches_input(&text), Ok(true)) {
            return Ok(text);
        }
    }
    flat
}

fn verified_flat_projection(
    name: &str,
    root: &kq_format::mdl::Node,
    animations: &str,
    header_text: &str,
    pykotor: bool,
    matches_input: &impl Fn(&str) -> Result<bool>,
) -> Result<String> {
    use kq_format::mdl::{NodeKind, Vec3};
    if !matches!(root.children.as_slice(), [node] if node.kind == NodeKind::Trimesh
        && node.name == mesh_node_name(name) && node.children.is_empty())
    {
        ensure!(
            root.kind == NodeKind::Dummy && !root.children.is_empty(),
            "tile ASCII export requires a dummy root and at least one child"
        );
        let project = |mode| {
            project_tile(
                name,
                &root.children,
                animations,
                header_text.to_owned(),
                pykotor,
                mode,
            )
        };
        let text = project(VertexProjectionMode::Flat)?;
        if matches_input(&text)? {
            return Ok(text);
        }
        if !pykotor
            && super::hierarchy::ordered_nodes(name, &root.children)
                .iter()
                .any(|(_, node)| matches!(node.kind, NodeKind::Danglymesh | NodeKind::Skin))
        {
            let welded = project(VertexProjectionMode::WeldDeformation)?;
            if matches_input(&welded)? {
                return Ok(welded);
            }
        }
        bail!("this MDL/MDX pair cannot round-trip through the tile ASCII compiler");
    }
    let node = &root.children[0];
    ensure!(
        root.kind == NodeKind::Dummy && node.kind == NodeKind::Trimesh,
        "tile ASCII export requires a dummy root and trimesh"
    );
    let mesh = node.mesh.as_ref().context("model has no mesh geometry")?;
    ensure!(
        mesh.verts.len() == mesh.tverts.len(),
        "static export requires one UV per vertex"
    );
    ensure!(
        mesh.tverts1.is_empty() || mesh.tverts1.len() == mesh.verts.len(),
        "static export requires one lightmap UV per vertex"
    );

    let positions: Vec<_> = mesh.verts.iter().map(|v| v.position).collect();
    let indices: Vec<_> = (0..positions.len()).collect();
    let project = |positions, indices| {
        project(
            name,
            node,
            positions,
            indices,
            animations,
            header_text.to_owned(),
            pykotor,
        )
    };
    let text = project(&positions, &indices)?;
    if matches_input(&text)? {
        return Ok(text);
    }

    // Binary UV seams duplicate positions. Weld only equal stored positions
    // and normals so both sides contribute to the same smoothing group.
    let mut welded = Vec::new();
    let mut shared = HashMap::new();
    let bits = |v: Vec3| [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()];
    let indices: Vec<_> = mesh
        .verts
        .iter()
        .map(|v| {
            *shared
                .entry((bits(v.position), v.normal.map(bits)))
                .or_insert_with(|| {
                    let index = welded.len();
                    welded.push(v.position);
                    index
                })
        })
        .collect();
    if welded.len() < positions.len() {
        let text = project(&welded, &indices)?;
        if matches_input(&text)? {
            return Ok(text);
        }
    }
    bail!("this MDL/MDX pair cannot round-trip through the tile ASCII compiler")
}

fn mesh_node_name(model: &str) -> &'static str {
    if model.eq_ignore_ascii_case("mesh") {
        "geometry"
    } else {
        "mesh"
    }
}

fn project(
    name: &str,
    node: &kq_format::mdl::Node,
    positions: &[kq_format::mdl::Vec3],
    indices: &[usize],
    animations: &str,
    mut text: String,
    pykotor: bool,
) -> Result<String> {
    use std::fmt::Write;
    write_mesh(
        &mut text,
        name,
        node,
        MeshProjection::Flat { positions, indices },
        (MeshRows::Plain, &[]),
        pykotor,
    )?;
    writeln!(text, "endmodelgeom {name}")?;
    text.push_str(animations);
    writeln!(text, "donemodel {name}")?;
    Ok(text)
}

fn decoded_header(model: &kq_format::mdl::Model) -> Result<AsciiHeader> {
    Ok(AsciiHeader {
        class: ModelClassification::parse(&model.classification)
            .context("unknown Odyssey model classification")?,
        subclass: model
            .classification_unk1
            .try_into()
            .context("invalid classification byte")?,
        settings: TileSettings {
            affected_by_fog: model.ignorefog == 0,
            animation_scale: model.animation_scale,
        },
    })
}

pub(super) fn parse_model(
    model: &kq_format::mdl::Model,
    use_stored_vertices: bool,
    allow_empty_render_mesh: bool,
) -> Result<TileAscii> {
    use kq_format::mdl::NodeKind;
    let root = model.root.as_deref().context("model has no root node")?;
    ensure!(
        root.kind == NodeKind::Dummy && root.name == model.name && !root.children.is_empty(),
        "model needs a named dummy root and at least one child"
    );
    ensure!(
        root.controllers
            .iter()
            .all(|row| matches!(row.controller_type, 8 | 20)),
        "model root has unsupported static controllers"
    );
    for (_, node) in super::hierarchy::ordered_nodes(&model.name, &root.children) {
        let supported = |kind| match node.kind {
            NodeKind::Emitter | NodeKind::Light => true,
            NodeKind::Trimesh
            | NodeKind::Danglymesh
            | NodeKind::Skin
            | NodeKind::Lightsaber
            | NodeKind::Aabb => {
                matches!(kind, 8 | 20 | 36 | 100 | 132)
            }
            _ => matches!(kind, 8 | 20),
        };
        if let Some(controller) = node
            .controllers
            .iter()
            .find(|row| !supported(row.controller_type))
        {
            bail!(
                "node {} has unsupported static controller {} ({})",
                node.name,
                controller.name,
                controller.controller_type
            );
        }
    }
    let position = root.position;
    let orientation = root.orientation;
    ensure!(
        [position.x, position.y, position.z] == [0.; 3]
            && [orientation.x, orientation.y, orientation.z, orientation.w] == [0., 0., 0., 1.],
        "model root must use the identity transform"
    );
    // This projection uses line-oriented, unquoted Odyssey ASCII tokens.
    // Reject text that could be interpreted as a new directive or comment.
    let document = serde_json::to_value(model)?;
    let mut values = vec![&document];
    while let Some(value) = values.pop() {
        match value {
            serde_json::Value::Object(fields) => values.extend(fields.values()),
            serde_json::Value::Array(items) => values.extend(items),
            serde_json::Value::String(text) => ensure!(
                !text.contains(['\r', '\n', '#', '\0']),
                "model document contains text that cannot be represented in Odyssey ASCII"
            ),
            _ => {}
        }
    }
    let supermodel = if model.supermodel.is_empty() {
        "NULL"
    } else {
        &model.supermodel
    };
    let header = model_header(&model.name, supermodel, decoded_header(model)?);
    let clips = super::animation::project_clips(model, &root.children, &Default::default())?;
    let project = |mode| {
        project_tile(
            &model.name,
            &root.children,
            &clips,
            header.clone(),
            false,
            mode,
        )
    };
    if use_stored_vertices {
        return parse_tile_geometry(
            &project(VertexProjectionMode::Stored)?,
            allow_empty_render_mesh,
        );
    }
    let flat = project(VertexProjectionMode::Flat)?;
    match parse_tile(&flat) {
        Err(error) if error.is::<CancelledSmoothingNormal>() => {
            let stored = project(VertexProjectionMode::StoredIfAvailable)
                .context("projecting stored vertices after normal smoothing failed")?;
            parse_tile(&stored).context("compiling stored vertices after normal smoothing failed")
        }
        result => result,
    }
}

fn model_header(name: &str, supermodel: &str, header: AsciiHeader) -> String {
    let class = if header.class == ModelClassification::Tile {
        "Tile"
    } else {
        header.class.as_str()
    };
    let subclass = if header.subclass == header.class.default_subclass() {
        String::new()
    } else {
        format!("classification_unk1 {}\n", header.subclass)
    };
    format!(
        "newmodel {name}\nsetsupermodel {name} {supermodel}\nclassification {class}\n{subclass}ignorefog {}\nsetanimationscale {}\nbeginmodelgeom {name}\nnode dummy {name}\n  parent NULL\nendnode\n",
        u8::from(!header.settings.affected_by_fog),
        header.settings.animation_scale
    )
}

#[derive(Clone, Copy)]
enum VertexProjectionMode {
    Flat,
    WeldDeformation,
    Stored,
    StoredIfAvailable,
}

fn project_tile(
    name: &str,
    nodes: &[kq_format::mdl::Node],
    animations: &str,
    mut text: String,
    pykotor: bool,
    mode: VertexProjectionMode,
) -> Result<String> {
    use kq_format::mdl::NodeKind;
    use std::fmt::Write;

    let ordered = super::hierarchy::ordered_nodes(name, nodes);
    for &(parent, node) in &ordered {
        if node.kind == NodeKind::Dummy {
            super::hierarchy::write(&mut text, node, parent, pykotor)?;
        }
    }
    for (parent, node) in ordered {
        if node.kind == NodeKind::Dummy {
            continue;
        }
        if node.kind == NodeKind::Reference {
            ensure!(
                node.children.is_empty(),
                "reference node may not have children"
            );
            super::hierarchy::write_reference(&mut text, node, parent, pykotor)?;
            continue;
        }
        if node.kind == NodeKind::Emitter {
            ensure!(
                node.children.is_empty(),
                "emitter node may not have children"
            );
            super::emitter::write(&mut text, parent, node, pykotor)?;
            continue;
        }
        if node.kind == NodeKind::Light {
            ensure!(node.children.is_empty(), "light node may not have children");
            super::light::write(&mut text, parent, node, pykotor)?;
            continue;
        }
        if node.kind == NodeKind::Aabb {
            ensure!(node.children.is_empty(), "AABB node may not have children");
            super::collision::write(&mut text, parent, node, pykotor)?;
            continue;
        }
        if node.kind == NodeKind::Lightsaber {
            ensure!(!pykotor, "Lightsaber blade arrays require native mdl-ascii");
            write_lightsaber(&mut text, parent, node)?;
            continue;
        }
        ensure!(
            matches!(
                node.kind,
                NodeKind::Trimesh | NodeKind::Danglymesh | NodeKind::Skin
            ),
            "unsupported render mesh kind in tile export"
        );
        let mesh = node.mesh.as_ref().context("model has no mesh geometry")?;
        let rows = match node.kind {
            NodeKind::Danglymesh => {
                ensure!(
                    mesh.verts.len() == mesh.constraints.len(),
                    "danglymesh constraints disagree with vertex count"
                );
                MeshRows::Constraints(&mesh.constraints)
            }
            NodeKind::Skin => {
                ensure!(
                    mesh.verts.len() == mesh.weights.len(),
                    "skin weights disagree with vertex count"
                );
                MeshRows::Weights(&mesh.weights)
            }
            _ => MeshRows::Plain,
        };
        ensure!(
            !pykotor || matches!(rows, MeshRows::Plain),
            "deformed meshes require native mdl-ascii for an exact export"
        );
        let stored = match mode {
            VertexProjectionMode::Stored => true,
            VertexProjectionMode::StoredIfAvailable => mesh.verts.iter().all(|vertex| {
                vertex.normal.is_some()
                    && vertex.uv.is_some()
                    && (mesh.tverts1.is_empty() || vertex.uv2.is_some())
            }),
            _ => false,
        };
        if stored {
            let source_rows: Vec<_> = (0..mesh.verts.len()).collect();
            write_mesh(
                &mut text,
                parent,
                node,
                MeshProjection::Stored,
                (rows, &source_rows),
                pykotor,
            )?;
            continue;
        }
        let (positions, indices, source_rows) =
            if matches!(mode, VertexProjectionMode::WeldDeformation) {
                match rows {
                    MeshRows::Constraints(constraints) => {
                        weld_vertices(mesh, constraints.iter().map(|value| value.to_bits()))
                    }
                    MeshRows::Weights(weights) => weld_vertices(
                        mesh,
                        weights.iter().map(|row| {
                            row.influences
                                .iter()
                                .map(|(bone, weight)| (bone, weight.to_bits()))
                                .collect::<Vec<_>>()
                        }),
                    ),
                    MeshRows::Plain => direct_vertices(mesh),
                }
            } else {
                direct_vertices(mesh)
            };
        write_mesh(
            &mut text,
            parent,
            node,
            MeshProjection::Flat {
                positions: &positions,
                indices: &indices,
            },
            (rows, &source_rows),
            pykotor,
        )?;
    }
    writeln!(text, "endmodelgeom {name}")?;
    text.push_str(animations);
    writeln!(text, "donemodel {name}")?;
    Ok(text)
}

fn write_lightsaber(text: &mut String, parent: &str, node: &kq_format::mdl::Node) -> Result<()> {
    use std::fmt::Write;
    let mesh = node.mesh.as_ref().context("Lightsaber has no base mesh")?;
    let blade = node
        .saber
        .as_ref()
        .context("Lightsaber has no dedicated blade arrays")?;
    let [first, second] = blade
        .sequence_counters
        .context("Lightsaber sequence counters are missing")?;
    writeln!(text, "node lightsaber {}\n{{", node.name)?;
    writeln!(text, "  parent {parent}\n  bitmap {}", mesh.bitmap)?;
    write_header_appearance(text, mesh)?;
    write_distinct_mesh_orientation(text, node, false)?;
    write_mesh_transform(text, node, false)?;
    writeln!(text, "  inv_count {first} {second}")?;
    writeln!(text, "  verts {}", mesh.verts.len())?;
    for (index, vertex) in mesh.verts.iter().enumerate() {
        let p = vertex.position;
        // Native blade nodes do not store base normals or UVs in an MDX.
        writeln!(text, "    {index} {} {} {} 0 0 1 0 0", p.x, p.y, p.z)?;
    }
    writeln!(text, "  faces {}", mesh.faces.len())?;
    for face in &mesh.faces {
        let (a, b, c) = (face.v1, face.v2, face.v3);
        writeln!(text, "    {a} {b} {c} 1 {a} {b} {c} {}", face.material)?;
    }
    writeln!(text, "  saber_verts {}", blade.vertices.len())?;
    for vertex in &blade.vertices {
        let p = vertex.position;
        let n = vertex.normal.context("blade normal is missing")?;
        let uv = vertex.uv.context("blade UV is missing")?;
        writeln!(
            text,
            "    {} {} {} {} {} {} {} {}",
            p.x, p.y, p.z, n.x, n.y, n.z, uv.x, uv.y
        )?;
    }
    writeln!(text, "}}")?;
    Ok(())
}

#[derive(Clone, Copy)]
enum MeshRows<'a> {
    Plain,
    Constraints(&'a [f32]),
    Weights(&'a [kq_format::mdl::Weight]),
}

type VertexProjection = (Vec<kq_format::mdl::Vec3>, Vec<usize>, Vec<usize>);

fn direct_vertices(mesh: &kq_format::mdl::Mesh) -> VertexProjection {
    let positions: Vec<_> = mesh.verts.iter().map(|v| v.position).collect();
    let indices: Vec<_> = (0..positions.len()).collect();
    (positions, indices.clone(), indices)
}

fn weld_vertices<T: Eq + std::hash::Hash>(
    mesh: &kq_format::mdl::Mesh,
    attributes: impl Iterator<Item = T>,
) -> VertexProjection {
    let mut positions = Vec::new();
    let mut source_rows = Vec::new();
    let mut shared = HashMap::new();
    let bits = |v: kq_format::mdl::Vec3| [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()];
    let indices = mesh
        .verts
        .iter()
        .zip(attributes)
        .enumerate()
        .map(|(source, (vertex, attributes))| {
            *shared
                .entry((bits(vertex.position), vertex.normal.map(bits), attributes))
                .or_insert_with(|| {
                    let index = positions.len();
                    positions.push(vertex.position);
                    source_rows.push(source);
                    index
                })
        })
        .collect();
    (positions, indices, source_rows)
}

pub(super) fn has_mesh_transform(position: [f32; 3], orientation: [f32; 4]) -> bool {
    position.map(f32::to_bits) != [0; 3]
        || orientation.map(f32::to_bits) != [0, 0, 0, 1_f32.to_bits()]
}

pub(super) fn mesh_static_value<const N: usize>(
    node: &kq_format::mdl::Node,
    kind: u32,
    label: &str,
) -> Result<Option<[f32; N]>> {
    let mut controllers = node
        .controllers
        .iter()
        .filter(|row| row.controller_type == kind);
    let Some(controller) = controllers.next() else {
        return Ok(None);
    };
    ensure!(
        controllers.next().is_none(),
        "duplicate mesh static {label} controller"
    );
    let [row] = controller.rows.as_slice() else {
        bail!("mesh static {label} requires one time-zero row");
    };
    ensure!(
        row.time == 0. && !controller.bezier,
        "mesh static {label} requires a non-Bezier time-zero row"
    );
    let values = row
        .data
        .as_slice()
        .try_into()
        .with_context(|| format!("mesh static {label} requires {N} values"))?;
    Ok(Some(values))
}

fn write_distinct_mesh_orientation(
    text: &mut String,
    node: &kq_format::mdl::Node,
    pykotor: bool,
) -> Result<()> {
    use std::fmt::Write;

    let q = node.orientation;
    if let Some(rotation) = mesh_static_value::<4>(node, 20, "orientation")? {
        if rotation.map(f32::to_bits) != [q.x, q.y, q.z, q.w].map(f32::to_bits) {
            ensure!(
                !pykotor,
                "use native mdl-ascii for distinct mesh orientations"
            );
            let [x, y, z, w] = rotation;
            writeln!(text, "  controllerorientationquat {x} {y} {z} {w}")?;
        }
    }
    Ok(())
}

pub(super) fn write_mesh_transform(
    text: &mut String,
    node: &kq_format::mdl::Node,
    pykotor: bool,
) -> Result<()> {
    use std::fmt::Write;

    let position = [node.position.x, node.position.y, node.position.z];
    let q = node.orientation;
    let scale = mesh_static_value::<1>(node, 36, "scale")?.map(|[scale]| scale);
    if let Some([alpha]) = mesh_static_value(node, 132, "alpha")? {
        writeln!(text, "  alpha {alpha}")?;
    }
    if let Some([r, g, b]) = mesh_static_value(node, 100, "selfillumcolor")? {
        writeln!(text, "  selfillumcolor {r} {g} {b}")?;
    }
    if scale.is_none() && !has_mesh_transform(position, [q.x, q.y, q.z, q.w]) {
        return Ok(());
    }
    let [x, y, z] = position;
    writeln!(text, "  position {x} {y} {z}")?;
    if pykotor {
        let length = q.x.hypot(q.y).hypot(q.z);
        let angle = 2. * length.atan2(q.w);
        let [x, y, z] = if length == 0. {
            [0., 0., 1.]
        } else {
            [q.x / length, q.y / length, q.z / length]
        };
        writeln!(text, "  orientation {x} {y} {z} {angle}")?;
    } else {
        writeln!(text, "  orientationquat {} {} {} {}", q.x, q.y, q.z, q.w)?;
    }
    if let Some(scale) = scale {
        writeln!(text, "  scale {scale}")?;
    }
    Ok(())
}

enum MeshProjection<'a> {
    Flat {
        positions: &'a [kq_format::mdl::Vec3],
        indices: &'a [usize],
    },
    Stored,
}

fn write_mesh(
    text: &mut String,
    name: &str,
    node: &kq_format::mdl::Node,
    projection: MeshProjection<'_>,
    (rows, source_rows): (MeshRows<'_>, &[usize]),
    pykotor: bool,
) -> Result<()> {
    use std::fmt::Write;

    let mesh = node.mesh.as_ref().context("model has no mesh geometry")?;
    let lightmapped = !mesh.tverts1.is_empty();
    let kind = match rows {
        MeshRows::Plain => "trimesh",
        MeshRows::Constraints(_) => "danglymesh",
        MeshRows::Weights(_) => "skin",
    };
    let stored = matches!(projection, MeshProjection::Stored);
    writeln!(text, "node {kind} {}", node.name)?;
    if stored {
        writeln!(text, "{{")?;
    }
    writeln!(text, "  parent {name}\n  bitmap {}", mesh.bitmap)?;
    write_header_appearance(text, mesh)?;
    write_distinct_mesh_orientation(text, node, pykotor)?;
    write_mesh_transform(text, node, pykotor)?;
    write_uv_animation(text, mesh)?;
    write_inverted_counter(text, node)?;
    if lightmapped {
        writeln!(text, "  lightmap {}", mesh.lightmap)?;
        writeln!(text, "  lightmapped 1")?;
    }
    match projection {
        MeshProjection::Stored => {
            writeln!(text, "  verts {}", mesh.verts.len())?;
            for (index, v) in mesh.verts.iter().enumerate() {
                let p = v.position;
                let n = v.normal.context("mesh vertex has no stored normal")?;
                let uv = v.uv.context("mesh vertex has no stored diffuse UV")?;
                write!(
                    text,
                    "    {index} {} {} {} {} {} {} {} {}",
                    p.x, p.y, p.z, n.x, n.y, n.z, uv.x, uv.y
                )?;
                if lightmapped {
                    let uv = v.uv2.context("mesh vertex has no stored lightmap UV")?;
                    write!(text, " {} {}", uv.x, uv.y)?;
                }
                writeln!(text)?;
            }
            writeln!(text, "  faces {}", mesh.faces.len())?;
            for face in &mesh.faces {
                writeln!(
                    text,
                    "    {} {} {} 1 -1 -1 -1 {}",
                    face.v1, face.v2, face.v3, face.material
                )?;
            }
        }
        MeshProjection::Flat { positions, indices } => {
            writeln!(text, "  verts {}", positions.len())?;
            for p in positions {
                writeln!(text, "    {} {} {}", p.x, p.y, p.z)?;
            }
            writeln!(text, "  tverts {}", mesh.tverts.len())?;
            for uv in &mesh.tverts {
                writeln!(text, "    {} {}", uv.x, uv.y)?;
            }
            if lightmapped {
                writeln!(text, "  tverts1 {}", mesh.tverts1.len())?;
                for uv in &mesh.tverts1 {
                    writeln!(text, "    {} {}", uv.x, uv.y)?;
                }
                writeln!(text, "  texindices1 {}", mesh.faces.len())?;
                for face in &mesh.faces {
                    writeln!(text, "    {} {} {}", face.v1, face.v2, face.v3)?;
                }
            }
            writeln!(text, "  faces {}", mesh.faces.len())?;
            let vertex = |i: i32| {
                indices
                    .get(i as usize)
                    .context("face references a missing vertex")
            };
            for face in &mesh.faces {
                writeln!(
                    text,
                    "    {} {} {} 1 {} {} {} {}",
                    vertex(face.v1)?,
                    vertex(face.v2)?,
                    vertex(face.v3)?,
                    face.t1,
                    face.t2,
                    face.t3,
                    face.material
                )?;
            }
        }
    }
    match rows {
        MeshRows::Constraints(constraints) => {
            writeln!(text, "  displacement {}", mesh.displacement)?;
            writeln!(text, "  tightness {}", mesh.tightness)?;
            writeln!(text, "  period {}", mesh.period)?;
            writeln!(text, "  constraints {}", source_rows.len())?;
            for &source in source_rows {
                writeln!(text, "    {}", constraints[source])?;
            }
        }
        MeshRows::Weights(weights) => {
            writeln!(text, "  weights {}", source_rows.len())?;
            for &source in source_rows {
                write!(text, "   ")?;
                for (bone, weight) in &weights[source].influences {
                    write!(text, " {bone} {weight}")?;
                }
                writeln!(text)?;
            }
        }
        MeshRows::Plain => {}
    }
    writeln!(text, "{}", if stored { "}" } else { "endnode" })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const INPUT: &str = "
newmodel sample
beginmodelgeom sample
node dummy sample
parent NULL
endnode
node trimesh mesh
parent sample
bitmap stone
verts 4
0 0 0
1 0 0
0 1 0
0 0 1
tverts 5
0 0
1 0
0 1
0.5 0.5
1 1
faces 2
0 1 2 1 0 1 2 1
0 3 1 1 3 4 1 1
endnode
endmodelgeom sample
donemodel sample
";

    #[test]
    fn requires_the_named_binary_supermodel_before_writing() {
        use super::super::{encode_tile, model_build_ascii, model_build_ascii_with_supermodel};
        use kq_index::Game;

        let parent = encode_tile(
            Game::K1,
            &parse_tile(&INPUT.replace("sample", "base")).unwrap(),
        )
        .unwrap();
        let source = INPUT.replace(
            "beginmodelgeom sample",
            "setsupermodel sample base\nbeginmodelgeom sample",
        );
        let tmp = tempfile::tempdir().unwrap();
        let output = tmp.path().join("child");
        assert!(parse(&source).is_err());
        assert!(model_build_ascii(Game::K1, &source, &output, false).is_err());
        assert!(model_build_ascii_with_supermodel(
            Game::K2,
            &source,
            Some(&parent.mdl),
            &output,
            false
        )
        .is_err());
        assert!(!output.exists());
        model_build_ascii_with_supermodel(Game::K1, &source, Some(&parent.mdl), &output, true)
            .unwrap();
        assert!(!output.exists());
        model_build_ascii_with_supermodel(Game::K1, &source, Some(&parent.mdl), &output, false)
            .unwrap();
        let mdl = std::fs::read(output.join("sample.mdl")).unwrap();
        let mdx = std::fs::read(output.join("sample.mdx")).unwrap();
        assert_eq!(&mdl[148..153], b"base\0");
        assert_eq!(mdx, parent.mdx);
        let path = output.join("sample.mdl");
        assert!(super::super::ascii_from_pair(&mdl, &mdx, &path).is_err());
        for pykotor in [false, true] {
            let text = super::super::ascii_from_pair_with_supermodel(
                &mdl,
                &mdx,
                &path,
                &parent.mdl,
                pykotor,
            )
            .unwrap();
            assert!(text.contains("setsupermodel sample base\n"));
        }
    }

    #[test]
    fn retains_native_uv_animation_through_ascii_round_trip() {
        let source = INPUT.replace(
            "bitmap stone",
            "bitmap stone\nanimateuv 1\nuvdirectionx -0.125\nuvdirectiony 0.25\nuvjitter 0.0625\nuvjitterspeed 2",
        );
        let tile = parse_tile(&source).unwrap();
        assert!(parse(&source).is_err());
        let path = std::path::Path::new("sample.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_tile(game, &tile).unwrap();
            let model = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            let root = model.root.unwrap();
            let mesh = root.children[0].mesh.as_ref().unwrap();
            let settings = mesh.uv_animation.unwrap();
            assert!(settings.enabled);
            assert_eq!(settings.direction, [-0.125, 0.25]);
            assert_eq!(settings.jitter, 0.0625);
            assert_eq!(settings.jitter_speed, 2.);
            let ascii = export(&pair.mdl, &pair.mdx, path, true, false).unwrap();
            let rebuilt = super::super::encode_tile(game, &parse_tile(&ascii).unwrap()).unwrap();
            assert_eq!(rebuilt.mdl, pair.mdl);
            assert_eq!(rebuilt.mdx, pair.mdx);
        }
    }

    #[test]
    fn preserves_dangly_constraints_when_a_vertex_splits_at_a_uv_seam() {
        let source = INPUT
            .replace("node trimesh mesh", "node danglymesh mesh")
            .replace("endnode\nendmodelgeom", "displacement 0.5\ntightness 0.75\nperiod 2.25\nconstraints 4\n0\n32\n128\n224\nendnode\nendmodelgeom");
        let tile = parse_tile(&source).unwrap();
        let deform = &tile.dangly[0].1;
        assert_eq!(deform.constraints, [0., 32., 128., 0., 224.]);
        let path = std::path::Path::new("sample.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_tile(game, &tile).unwrap();
            let text = export(&pair.mdl, &pair.mdx, path, true, false).unwrap();
            assert!(text.contains("node danglymesh mesh\n"));
            let rebuilt = parse_tile(&text).unwrap();
            assert_eq!(rebuilt.dangly[0].1.constraints, deform.constraints);
            assert_eq!(
                super::super::encode_tile(game, &rebuilt).unwrap().mdl,
                pair.mdl
            );
            assert!(export(&pair.mdl, &pair.mdx, path, true, true).is_err());
        }
    }

    #[test]
    fn preserves_skin_weights_and_bind_poses_across_a_uv_seam() {
        let source = INPUT
            .replace(
                "node trimesh mesh",
                "node dummy bone\nparent sample\nposition 0 0 1\nendnode\nnode skin mesh",
            )
            .replace(
                "endnode\nendmodelgeom",
                "weights 4\nbone 1\nsample 1\nbone 0.25 sample 0.75\nsample 1\nendnode\nendmodelgeom",
            );
        let tile = parse_tile(&source).unwrap();
        let weights = &tile.skins[0].1;
        assert_eq!(weights.len(), 5);
        assert_eq!(weights[0], weights[3]);
        assert_ne!(weights[0], weights[1]);
        let path = std::path::Path::new("sample.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_tile(game, &tile).unwrap();
            let text = export(&pair.mdl, &pair.mdx, path, true, false).unwrap();
            let rebuilt = super::super::encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
            assert_eq!(rebuilt.mdl, pair.mdl);
            assert_eq!(rebuilt.mdx, pair.mdx);
        }
    }

    #[test]
    fn splits_uv_seams_without_splitting_smoothed_normals() {
        let mesh = parse(INPUT).unwrap();
        assert_eq!(mesh.vertices.len(), 5);
        assert_eq!(mesh.triangles, [[0, 1, 2], [3, 4, 1]]);
        assert_ne!(mesh.vertices[0].uv, mesh.vertices[3].uv);
        assert_eq!(mesh.vertices[0].normal, mesh.vertices[3].normal);
        assert!((mesh.vertices[0].normal[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert_eq!(
            parse(&INPUT.replace("0 3 1 1", "0 3 1 0"))
                .unwrap()
                .vertices
                .len(),
            6
        );
    }

    #[test]
    fn round_trips_independent_lightmap_seams() {
        let source = INPUT
            .replace("3 4 1 1", "0 4 1 1")
            .replace("bitmap stone", "bitmap stone\nbitmap2 atlas\nlightmapped 1")
            .replace(
                "faces 2",
                "tverts1 5\n0 0\n1 0\n0 1\n0.25 0.5\n1 1\ntexindices1 2\n0 1 2\n3 4 1\nfaces 2",
            );
        let mesh = parse(&source).unwrap();
        assert_eq!(mesh.vertices.len(), 5);
        assert_eq!(mesh.vertices[0].uv, mesh.vertices[3].uv);
        assert_eq!(mesh.vertices[0].normal, mesh.vertices[3].normal);
        let lightmap = mesh.lightmap.as_ref().unwrap();
        assert_eq!(lightmap.texture, "atlas");
        assert_eq!(lightmap.coordinates[3], [0.25, 0.5]);
        assert_ne!(lightmap.coordinates[0], lightmap.coordinates[3]);
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_model(game, &mesh).unwrap();
            let ascii = export(
                &pair.mdl,
                &pair.mdx,
                std::path::Path::new("sample.mdl"),
                false,
                false,
            )
            .unwrap();
            assert!(ascii.contains("texindices1 2"));
            let rebuilt = super::super::encode_model(game, &parse(&ascii).unwrap()).unwrap();
            assert_eq!((pair.mdl, pair.mdx), (rebuilt.mdl, rebuilt.mdx));
        }
        let missing_uv = parse(&source.replace("3 4 1\nfaces", "5 4 1\nfaces")).unwrap_err();
        assert!(missing_uv.to_string().contains("missing lightmap UV"));
    }

    #[test]
    fn falls_back_to_inline_vertices_for_stored_normals() {
        let mut mesh = parse(INPUT).unwrap();
        mesh.vertices[0].normal = [1., 0., 0.];
        let path = std::path::Path::new("sample.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_model(game, &mesh).unwrap();
            let source = export(&pair.mdl, &pair.mdx, path, false, false).unwrap();
            assert!(source.contains("node trimesh mesh\n{\n"));
            let rebuilt = super::super::encode_tile(game, &parse_tile(&source).unwrap()).unwrap();
            assert_eq!(rebuilt.mdl, pair.mdl);
            assert_eq!(rebuilt.mdx, pair.mdx);
            assert!(export(&pair.mdl, &pair.mdx, path, false, true).is_err());
        }
    }

    #[test]
    fn decoded_model_reuses_stored_normals_when_smoothing_cancels() {
        let source = "newmodel room
classification Tile
beginmodelgeom room
                      node dummy room
parent NULL
endnode
                      node trimesh panel
{
parent room
bitmap stone
verts 3
                      0 0 0 0 0 0 1 0 0
1 1 0 0 0 0 1 1 0
2 0 1 0 0 0 1 0 1
                      faces 2
0 1 2 1 -1 -1 -1 1
0 2 1 1 -1 -1 -1 1
}
                      endmodelgeom room
donemodel room
";
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_tile(game, &parse_tile(source).unwrap()).unwrap();
            let path = std::path::Path::new("room.mdl");
            let model = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            let document = parse_model(&model, false, false).unwrap();
            let rebuilt = super::super::encode_tile(game, &document).unwrap();
            assert_eq!((rebuilt.mdl, rebuilt.mdx), (pair.mdl, pair.mdx));
        }
    }

    #[test]
    fn round_trips_native_lightsaber_arrays_in_both_editions() {
        use std::fmt::Write;
        let mut source = String::from(
            "newmodel saber\nclassification Lightsaber\nbeginmodelgeom saber\nnode dummy saber\nparent NULL\nendnode\nnode lightsaber blade\n{\nparent saber\nbitmap blade_tex\ninv_count 97 94\nverts 176\n",
        );
        for i in 0..176 {
            let (x, y) = match i {
                1 => (1, 0),
                2 => (0, 1),
                _ => (0, 0),
            };
            writeln!(source, "{i} {x} {y} 0 0 0 1 0 0").unwrap();
        }
        source.push_str("faces 1\n0 1 2 1 0 1 2 1\nsaber_verts 176\n");
        for i in 0..176 {
            writeln!(source, "{i} 2 3 -0 1 0 0.25 0.75").unwrap();
        }
        source.push_str("}\nendmodelgeom saber\ndonemodel saber\n");
        let path = std::path::Path::new("saber.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_tile(game, &parse_tile(&source).unwrap()).unwrap();
            assert!(pair.mdx.is_empty());
            let ascii = super::super::ascii_from_pair(&pair.mdl, &pair.mdx, path).unwrap();
            assert!(ascii.contains("inv_count 97 94"));
            assert!(ascii.contains("0 2 3 -0 1 0 0.25 0.75"));
            let rebuilt = super::super::encode_tile(game, &parse_tile(&ascii).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            assert_eq!(pair.mdx, rebuilt.mdx);
        }
        assert!(parse_tile(&source.replace("inv_count 97 94\n", "")).is_err());
        assert!(parse_tile(&source.replace("saber_verts 176", "saber_verts 175")).is_err());
    }

    #[test]
    fn builds_flat_ascii_clips_and_rejects_truncated_tracks() {
        use kq_format::mdl;

        let source = INPUT.replace(
            "donemodel sample",
            "newanim open sample\nlength 1\ntranstime 0.125\nanimroot sample\n\
             event 0.5 cue\nnode dummy sample\nparent NULL\npositionkey 2\n\
             0 0 0 0\n1 0 0 1\norientationkey 2\n0 0 0 1 0\n1 0 0 1 0.35\nendnode\nnode dummy mesh\nparent sample\n\
             scalekey\n0 1\n1 0.5\nendlist\nendnode\ndoneanim open sample\ndonemodel sample",
        );
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("output");
        let game = kq_index::Game::K2;
        let report = super::super::model_build_ascii(game, &source, &target, true).unwrap();
        assert!(report.dry_run && !target.exists());
        super::super::model_build_ascii(game, &source, &target, false).unwrap();
        let mdl_path = target.join("sample.mdl");
        let mdl_bytes = std::fs::read(&mdl_path).unwrap();
        let mdx_bytes = std::fs::read(target.join("sample.mdx")).unwrap();
        let pair = mdl::read_with_mdx(&mdl_bytes, &mdx_bytes, &mdl_path).unwrap();
        let clip = &pair.animations[0];
        assert_eq!(clip.name, "open");
        assert_eq!(clip.events[0].name, "cue");
        assert_eq!(clip.nodes[0].controllers[0].rows[1].data, [0., 0., 1.]);
        assert_eq!(clip.nodes[0].children[0].controllers[0].rows[1].data, [0.5]);

        let ascii = super::super::ascii_from_pair(&mdl_bytes, &mdx_bytes, &mdl_path).unwrap();
        let tile = parse_tile(&ascii).unwrap();
        let rebuilt = super::super::encode_tile(game, &tile).unwrap();
        assert_eq!(rebuilt.mdl, mdl_bytes);
        assert_eq!(rebuilt.mdx, mdx_bytes);
        assert!(super::super::static_ascii_from_pair(&mdl_bytes, &mdx_bytes, &mdl_path).is_err());

        let mut altered = mdl_bytes;
        altered[12 + 82] ^= 1; // Reserved byte in the model header.
        assert!(mdl::read_with_mdx(&altered, &mdx_bytes, &mdl_path).is_ok());
        assert!(super::super::ascii_from_pair(&altered, &mdx_bytes, &mdl_path).is_err());

        let target = tmp.path().join("rejected");
        let invalid = source.replace("positionkey 2", "positionkey 3");
        assert!(super::super::model_build_ascii(game, &invalid, &target, false).is_err());
        assert!(!target.exists());
    }

    #[test]
    fn binds_multi_mesh_animation_keys_by_name() {
        let mesh = "node trimesh {name}\nparent room\nbitmap stone\nverts 3\n0 0 0\n1 0 0\n0 1 0\nfaces 1\n0 1 2 1 0 1 2 1\ntverts 3\n0 0\n1 0\n0 1\nendnode\n";
        let source = format!(
            "newmodel room\nbeginmodelgeom room\nnode dummy room\nparent NULL\nendnode\n{}{}\
             endmodelgeom room\nnewanim lift room\nlength 1\nanimroot room\n\
             node dummy back\nparent room\npositionkey 1\n1 0 0 2\nendnode\n\
             node dummy front\nparent room\nscalekey 1\n1 0.5\nendnode\n\
             doneanim lift room\ndonemodel room",
            mesh.replace("{name}", "front"),
            mesh.replace("{name}", "back"),
        );
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_tile(game, &parse_tile(&source).unwrap()).unwrap();
            let path = std::path::Path::new("room.mdl");
            let model = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            let nodes = &model.animations[0].nodes[0].children;
            assert_eq!(nodes[0].name, "front");
            assert_eq!(nodes[0].controllers[0].rows[0].data, [0.5]);
            assert_eq!(nodes[1].name, "back");
            assert_eq!(nodes[1].controllers[0].rows[0].data, [0., 0., 2.]);
            let text = super::super::ascii_from_pair(&pair.mdl, &pair.mdx, path).unwrap();
            let rebuilt = super::super::encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            assert_eq!(pair.mdx, rebuilt.mdx);
        }
        assert!(parse_tile(&source.replace("node dummy back", "node dummy missing")).is_err());
    }

    #[test]
    fn round_trips_static_dummy_groups_and_their_named_children() {
        let source = "newmodel room\nbeginmodelgeom room\nnode dummy room\nparent NULL\nendnode\n\
            node dummy anchor\nparent room\nposition 4 2 1\norientation 0 0 1 1.5707964\nendnode\n\
            node dummy bracket\nparent anchor\nposition 1 0 0\nendnode\n\
            node trimesh floor\nparent bracket\nbitmap stone\nverts 3\n0 0 0\n1 0 0\n0 1 0\n\
            faces 1\n0 1 2 1 0 1 2 1\ntverts 3\n0 0\n1 0\n0 1\nendnode\n\
            endmodelgeom room\ndonemodel room";
        let path = std::path::Path::new("room.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_tile(game, &parse_tile(source).unwrap()).unwrap();
            let model = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            let root = model.root.unwrap();
            let anchor = &root.children[0];
            assert_eq!(anchor.name, "anchor");
            assert_eq!(anchor.position.x, 4.);
            assert_eq!(anchor.children[0].children[0].name, "floor");
            let text = super::super::pykotor_ascii_from_pair(&pair.mdl, &pair.mdx, path).unwrap();
            let rebuilt = super::super::encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            assert_eq!(pair.mdx, rebuilt.mdx);
            let echoed = text.replace(
                "  position 4 2 1\n",
                "  position 4 2 1\n  positionkey\n    0 4 2 1\n  endlist\n  orientationkey\n    0 0 0 1 1.5707963267948968\n  endlist\n",
            );
            assert_ne!(echoed, text);
            let rebuilt = super::super::encode_tile(game, &parse_tile(&echoed).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            let contradictory = echoed.replace("    0 4 2 1", "    0 6 2 1");
            assert!(parse_tile(&contradictory).is_err());
            let invalid = source.replace("parent room\nposition", "parent bracket\nposition");
            assert!(super::super::encode_tile(game, &parse_tile(&invalid).unwrap()).is_err());
        }
    }

    #[test]
    fn round_trips_reference_nodes_in_both_ascii_styles() {
        let source = r#"newmodel room
beginmodelgeom room
node dummy room
parent NULL
endnode
node dummy pivot
parent room
endnode
node reference attachment
parent pivot
position 1 2 3
orientation 0 0 1 0.5
refmodel Accessory
reattachable true
endnode
endmodelgeom room
newanim open room
length 1
animroot room
node dummy room
parent NULL
endnode
node dummy pivot
parent room
endnode
node dummy attachment
parent pivot
positionkey
0 1 2 3
1 4 5 6
endlist
endnode
doneanim open room
donemodel room
"#;
        let path = std::path::Path::new("room.mdl");
        use super::super::{ascii_from_pair, encode_tile, pykotor_ascii_from_pair};
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = encode_tile(game, &parse_tile(source).unwrap()).unwrap();
            let model = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            let root = model.root.unwrap();
            let child = &root.children[0].children[0];
            assert_eq!(child.name, "attachment");
            let reference = child.reference.as_ref().unwrap();
            assert_eq!(reference.refmodel, "Accessory");
            assert_eq!(reference.reattachable, 1);
            for project in [ascii_from_pair, pykotor_ascii_from_pair] {
                let text = project(&pair.mdl, &pair.mdx, path).unwrap();
                let rebuilt = encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
                let alternate = text
                    .replace("refmodel Accessory", "model Accessory")
                    .replace("reattachable 1", "reattachable")
                    .replace(
                        "  node dummy room\n    parent NULL\n  endnode",
                        "  node dummy room\n  endnode",
                    );
                let rewritten = encode_tile(game, &parse_tile(&alternate).unwrap()).unwrap();
                assert_eq!(pair.mdl, rewritten.mdl);
                assert_eq!(pair.mdx, rewritten.mdx);
                assert_eq!(pair.mdl, rebuilt.mdl);
                assert_eq!(pair.mdx, rebuilt.mdx);
            }
        }
    }

    #[test]
    fn round_trips_nested_emitter_scalar_and_color_keys() {
        let source = "newmodel room\nbeginmodelgeom room\nnode dummy room\nparent NULL\nendnode\n\
            node dummy pivot\nparent room\nposition 2 0 0\nendnode\n\
            node emitter steam\nparent pivot\nupdate Fountain\nrender Normal\nblend Normal\nendnode\n\
            endmodelgeom room\nnewanim puff room\nlength 1\nanimroot room\n\
            node dummy steam\nparent pivot\nbirthratekey 2\n0 20\n1 0\nalphaendkey 2\n0 1\n1 0.25\n\
            colorstartbezierkey 2\n0 0 0 0 0.1 0.2 0.3 0.2 0.3 0.4\n1 0.5 0.6 0.7 0.2 0.3 0.4 0.3 0.4 0.5\nendnode\n\
            doneanim puff room\ndonemodel room";
        let path = std::path::Path::new("room.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_tile(game, &parse_tile(source).unwrap()).unwrap();
            let model = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            let pivot = &model.animations[0].nodes[0].children[0];
            assert_eq!(pivot.name, "pivot");
            assert!(pivot.controllers.is_empty());
            let emitter = &pivot.children[0];
            assert_eq!(emitter.name, "steam");
            assert_eq!(emitter.controllers[0].controller_type, 80);
            assert_eq!(emitter.controllers[0].rows[1].data, [0.25]);
            assert_eq!(emitter.controllers[1].controller_type, 88);
            assert_eq!(emitter.controllers[1].rows[0].data, [20.]);
            assert_eq!(emitter.controllers[1].rows[1].data, [0.]);
            assert_eq!(emitter.controllers[2].controller_type, 392);
            assert!(emitter.controllers[2].bezier);
            assert_eq!(
                emitter.controllers[2].rows[1].data,
                [0.5, 0.6, 0.7, 0.2, 0.3, 0.4, 0.3, 0.4, 0.5],
            );
            let text = super::super::ascii_from_pair(&pair.mdl, &pair.mdx, path).unwrap();
            let rebuilt = super::super::encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            assert_eq!(pair.mdx, rebuilt.mdx);
        }
        let wrong_parent = source.replace(
            "node dummy steam\nparent pivot",
            "node dummy steam\nparent room",
        );
        assert!(parse_tile(&wrong_parent).is_err());
    }

    #[test]
    fn round_trips_light_and_emitter_below_nested_render_meshes() {
        let mesh = |name: &str, parent: &str| {
            format!(
                "node trimesh {name}\nparent {parent}\nbitmap stone\nverts 3\n0 0 0\n1 0 0\n0 1 0\n\
                 tverts 3\n0 0\n1 0\n0 1\nfaces 1\n0 1 2 1 0 1 2 1\nendnode\n"
            )
        };
        let outer = mesh("mesh", "room");
        let inner = mesh("shelf", "mesh");
        let source = format!(
            "newmodel room\nbeginmodelgeom room\nnode dummy room\nparent NULL\nendnode\n\
             {outer}{inner}node light lamp\nparent mesh\nradius 6\nendnode\n\
             node emitter steam\nparent shelf\nupdate Fountain\nrender Normal\nblend Normal\nendnode\n\
             endmodelgeom room\ndonemodel room"
        );
        use super::super::{ascii_from_pair, encode_tile, pykotor_ascii_from_pair};
        let source = parse_tile(&source).unwrap();
        let path = std::path::Path::new("room.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = encode_tile(game, &source).unwrap();
            let model = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            let root = model.root.unwrap();
            let mesh = &root.children[0];
            assert_eq!(mesh.name, "mesh");
            assert_eq!(mesh.children[1].name, "lamp");
            let shelf = &mesh.children[0];
            assert_eq!(shelf.name, "shelf");
            assert_eq!(shelf.children[0].name, "steam");
            for project in [ascii_from_pair, pykotor_ascii_from_pair] {
                let text = project(&pair.mdl, &pair.mdx, path).unwrap();
                let rebuilt = encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
                assert_eq!(pair.mdl, rebuilt.mdl);
                assert_eq!(pair.mdx, rebuilt.mdx);
            }
        }
    }

    #[test]
    fn transformed_mesh_parents_keep_vertices_local_and_model_bounds_world_space() {
        use super::super::{ascii_from_pair, encode_tile};
        let shape = "parent sample\nbitmap stone\nverts 3\n0 0 0\n1 0 0\n0 1 0\n\
                     tverts 3\n0 0\n1 0\n0 1\nfaces 1\n0 1 2 1 0 1 2 1\nendnode";
        let source = format!(
            "newmodel room\nbeginmodelgeom room\nnode dummy room\nparent NULL\nendnode\n\
             node trimesh mesh\nposition 10 20 30\norientationquat 0.5 0.5 0.5 0.5\nscale 2\n{}\n\
             node trimesh child\nposition 0 0 2\n{}\nendmodelgeom room\ndonemodel room",
            shape
                .replace("parent sample", "parent room")
                .replace("0 1 2 1 0 1 2 1", "0 1 2 1 0 1 2 6"),
            shape
                .replace("parent sample", "parent mesh")
                .replace("0 1 2 1 0 1 2 1", "0 1 2 1 0 1 2 -1"),
        );
        let invalid = source.replace("0.5 0.5 0.5 0.5", "1 1 1 1");
        let duplicate = source.replace("orientationquat", "orientation 0 0 1 0\norientationquat");
        assert!(parse_tile(&duplicate).is_err());
        let path = std::path::Path::new("room.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            assert!(encode_tile(game, &parse_tile(&invalid).unwrap()).is_err());
            let pair = encode_tile(game, &parse_tile(&source).unwrap()).unwrap();
            let model = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            let root = model.root.unwrap();
            let parent = &root.children[0];
            let child = &parent.children[0];
            assert_eq!(parent.position.x, 10.);
            assert_eq!(parent.orientation.w, 0.5);
            assert_eq!(child.position.z, 2.);
            assert_eq!(parent.mesh.as_ref().unwrap().faces[0].material, 6);
            assert_eq!(child.mesh.as_ref().unwrap().faces[0].material, -1);
            assert_eq!(parent.controllers[0].rows[0].data, [10., 20., 30.]);
            assert_eq!(parent.controllers[1].rows[0].data, [0.5; 4]);
            assert_eq!(parent.controllers[2].controller_type, 36);
            assert_eq!(parent.controllers[2].rows[0].data, [2.]);
            assert_eq!(child.mesh.as_ref().unwrap().verts[0].position.z, 0.);
            let bound = |at| f32::from_le_bytes(pair.mdl[at..at + 4].try_into().unwrap());
            assert_eq!([bound(116), bound(120), bound(124)], [10., 20., 30.]);
            assert_eq!([bound(128), bound(132), bound(136)], [14., 22., 32.]);
            let text = ascii_from_pair(&pair.mdl, &pair.mdx, path).unwrap();
            let rebuilt = encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            assert_eq!(pair.mdx, rebuilt.mdx);
        }
    }

    #[test]
    fn native_ascii_distinguishes_light_radius_from_emitter_birth_rate() {
        let source = r#"newmodel room
beginmodelgeom room
  node dummy room
    parent NULL
  endnode
  node light lamp
    parent room
    radius 6
  endnode
  node emitter steam
    parent room
    update Fountain
    render Normal
    blend Normal
  endnode
endmodelgeom room
newanim pulse room
  length 1
  animroot room
  node dummy lamp
    parent room
    radiusbezierkey 2
      0 1 2 3
      1 4 5 6
  endnode
  node dummy steam
    parent room
    birthratekey 2
      0 12
      1 24
  endnode
doneanim pulse room
donemodel room"#;
        let pykotor = source.replace("birthratekey", "radiuskey").replace(
            "endmodelgeom",
            "node trimesh floor\n{\n  parent room\n  bitmap stone\n  verts 3\n\
             0 0 0 0 0 0 1 0 0\n  1 1 0 0 0 0 1 1 0\n  2 0 1 0 0 0 1 0 1\n\
             faces 1\n  0 1 2 0 -1 -1 -1 1\n}\nendmodelgeom",
        );
        let pykotor = parse_tile(&pykotor).unwrap();
        let invalid_radius = parse_tile(&source.replace("birthratekey", "radiuskey")).unwrap();
        let invalid = source
            .replace("radiusbezierkey", "birthratekey")
            .replace("0 1 2 3", "0 1")
            .replace("1 4 5 6", "1 4");
        let invalid = parse_tile(&invalid).unwrap();
        let source = parse_tile(source).unwrap();
        let path = std::path::Path::new("room.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_tile(game, &source).unwrap();
            let text = super::super::ascii_from_pair(&pair.mdl, &pair.mdx, path).unwrap();
            assert!(text.contains("radiusbezierkey"));
            assert!(text.contains("birthratekey"));
            let rebuilt = super::super::encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            assert_eq!(pair.mdx, rebuilt.mdx);
            let error = super::super::encode_tile(game, &invalid).err().unwrap();
            assert!(error
                .to_string()
                .contains("birth-rate keys require an emitter"));
            let error = super::super::encode_tile(game, &invalid_radius)
                .err()
                .unwrap();
            assert!(error
                .to_string()
                .contains("light animation keys require a light node"));
            let pair = super::super::encode_tile(game, &pykotor).unwrap();
            let text = super::super::ascii_from_pair(&pair.mdl, &pair.mdx, path).unwrap();
            assert!(text.contains("birthratekey"));
        }
    }

    #[test]
    fn native_ascii_round_trips_render_mesh_material_keys() {
        let source = r#"newmodel room
beginmodelgeom room
  node dummy room
    parent NULL
  endnode
  node trimesh panel
    parent room
    bitmap stone
    verts 3
      0 0 0
      1 0 0
      0 1 0
    tverts 3
      0 0
      1 0
      0 1
    faces 1
      0 1 2 1 0 1 2 1
  endnode
endmodelgeom room
newanim glow room
  length 1
  animroot room
  node dummy panel
    parent room
    alphakey 2
      0 1
      1 0.25
    selfillumcolorkey 2
      0 0 0 0
      1 0.125 0.5 0.875
  endnode
doneanim glow room
donemodel room"#;
        let wrong_target = source.replace(
            "node dummy panel\n    parent room",
            "node dummy room\n    parent NULL",
        );
        let wrong_target = parse_tile(&wrong_target).unwrap();
        let curves = source
            .replace("alphakey 2\n      0 1\n      1 0.25", "alphabezierkey 2\n      0 1 0.75 0.5\n      1 0.25 0.5 0.75")
            .replace(
                "selfillumcolorkey 2\n      0 0 0 0\n      1 0.125 0.5 0.875",
                "selfillumcolorbezierkey 2\n      0 0 0 0 0.125 0.25 0.375 0.25 0.375 0.5\n      1 0.125 0.5 0.875 0.25 0.5 0.75 0.375 0.625 0.875",
            );
        assert!(parse_tile(&curves.replace(
            "alphabezierkey 2",
            "alphakey 1\n      0 1\n    alphabezierkey 2",
        ))
        .is_err());
        let curves = parse_tile(&curves).unwrap();
        let source = parse_tile(source).unwrap();
        let path = std::path::Path::new("room.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_tile(game, &source).unwrap();
            let model = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            let controllers = &model.animations[0].nodes[0].children[0].controllers;
            assert_eq!(controllers[0].controller_type, 100);
            assert_eq!(controllers[0].rows[1].data, [0.125, 0.5, 0.875]);
            assert_eq!(controllers[1].controller_type, 132);
            assert_eq!(controllers[1].rows[1].data, [0.25]);
            let text = super::super::ascii_from_pair(&pair.mdl, &pair.mdx, path).unwrap();
            let rebuilt = super::super::encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            assert_eq!(pair.mdx, rebuilt.mdx);

            let pair = super::super::encode_tile(game, &curves).unwrap();
            let model = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            let controllers = &model.animations[0].nodes[0].children[0].controllers;
            assert_eq!(controllers[0].controller_type, 100);
            assert!(controllers[0].bezier);
            assert_eq!(
                controllers[0].rows[1].data,
                [0.125, 0.5, 0.875, 0.25, 0.5, 0.75, 0.375, 0.625, 0.875],
            );
            assert_eq!(controllers[1].controller_type, 132);
            assert!(controllers[1].bezier);
            assert_eq!(controllers[1].rows[1].data, [0.25, 0.5, 0.75]);
            let text = super::super::ascii_from_pair(&pair.mdl, &pair.mdx, path).unwrap();
            let rebuilt = super::super::encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            assert_eq!(pair.mdx, rebuilt.mdx);
            let mut pykotor =
                text.replace("selfillumcolorbezierkey", "verticaldisplacementbezierkey");
            let mesh = pykotor.find("node trimesh panel").unwrap();
            let mesh_end = pykotor.find("endmodelgeom").unwrap();
            pykotor.replace_range(
                mesh..mesh_end,
                "node trimesh panel\n{\n  parent room\n  bitmap stone\n  verts 3\n\
                 0 0 0 0 0 0 1 0 0\n  1 1 0 0 0 0 1 1 0\n  2 0 1 0 0 0 1 0 1\n\
                 faces 1\n  0 1 2 0 -1 -1 -1 1\n}\n",
            );
            let rebuilt = super::super::encode_tile(game, &parse_tile(&pykotor).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            assert_eq!(pair.mdx, rebuilt.mdx);
            let flat_alias =
                text.replace("selfillumcolorbezierkey", "verticaldisplacementbezierkey");
            assert!(parse_tile(&flat_alias).is_err());
            let inline_extra = pykotor[mesh..pykotor.find("endmodelgeom").unwrap()].replacen(
                "node trimesh panel",
                "node trimesh extra",
                1,
            );
            let mixed = flat_alias.replace("endmodelgeom", &format!("{inline_extra}endmodelgeom"));
            assert!(parse_tile(&mixed).is_err());

            let wrong_alias = pykotor.replace(
                "node dummy room\n    parent NULL\n  endnode\n  node dummy panel\n    parent room",
                "node dummy room\n    parent NULL",
            );
            assert_ne!(pykotor, wrong_alias);
            assert!(parse_tile(&wrong_alias).is_err());
            let error = super::super::encode_tile(game, &wrong_target)
                .err()
                .unwrap();
            assert!(error.to_string().contains("require a render mesh"));
        }
    }

    #[test]
    fn native_ascii_preserves_packed_and_plain_orientation_tracks() {
        let geometry =
            "newmodel room\nbeginmodelgeom room\nnode dummy room\nparent NULL\nendnode\n\
            node dummy hinge\nparent room\nendnode\nendmodelgeom room\n";
        let clip = "newanim turn room\nlength 1\nanimroot room\n\
            node dummy room\nparent NULL\norientationkey 2\n0 0 0 1 0\n1 0 0 1 1.25\nendnode\n\
            node dummy hinge\nparent room\norientationpackedkey 2\n0 0x7fdffbff\n1 0xd01ffbff\nendnode\n\
            doneanim turn room\ndonemodel room";
        let path = std::path::Path::new("room.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let source = format!("{geometry}{clip}");
            let pair = super::super::encode_tile(game, &parse_tile(&source).unwrap()).unwrap();
            let text = super::super::ascii_from_pair(&pair.mdl, &pair.mdx, path).unwrap();
            assert!(text.contains("orientationkey"));
            assert!(text.contains("orientationpackedkey"));
            assert!(text.contains("0xd01ffbff"));
            let rebuilt = super::super::encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            assert_eq!(pair.mdx, rebuilt.mdx);
            assert!(super::super::pykotor_ascii_from_pair(&pair.mdl, &pair.mdx, path).is_err());

            let compressed = format!("compress_quaternions 1\n{source}");
            let pair = super::super::encode_tile(game, &parse_tile(&compressed).unwrap()).unwrap();
            let (_, words) =
                kq_format::mdl::read_with_packed_orientations(&pair.mdl, &pair.mdx, path).unwrap();
            assert_eq!(words.len(), 2);
            assert_eq!(words[&(0, 0)][0].word, 0x7fdffbff);
        }
    }

    #[test]
    fn preserves_non_tile_classification_and_subclass_across_ascii_round_trip() {
        let source = INPUT.replace(
            "beginmodelgeom sample",
            "classification Flyer\nclassification_unk1 9\nbeginmodelgeom sample",
        );
        assert!(parse(&source).is_err());
        let path = std::path::Path::new("sample.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = super::super::encode_tile(game, &parse_tile(&source).unwrap()).unwrap();
            let default = super::super::encode_tile(game, &parse_tile(INPUT).unwrap()).unwrap();
            let mut expected = default.mdl;
            expected[92] = 64;
            expected[93] = 9;
            assert_eq!(pair.mdl, expected);
            assert_eq!(pair.mdx, default.mdx);
            let text = super::super::ascii_from_pair(&pair.mdl, &pair.mdx, path).unwrap();
            assert!(text.contains("classification flyer\nclassification_unk1 9"));
            let rebuilt = super::super::encode_tile(game, &parse_tile(&text).unwrap()).unwrap();
            assert_eq!(pair.mdl, rebuilt.mdl);
            assert_eq!(pair.mdx, rebuilt.mdx);
        }
        let duplicate = source.replace(
            "classification Flyer",
            "classification Character\nclassification Flyer",
        );
        assert!(parse_tile(&duplicate).is_err());
        let invalid_byte = source.replace("classification_unk1 9", "classification_unk1 256");
        assert!(parse_tile(&invalid_byte).is_err());
    }

    #[test]
    fn rejects_missing_uvs_and_unsupported_directives() {
        assert!(format!(
            "{:#}",
            parse(&INPUT.replace("3 4 1 1", "3 9 1 1")).unwrap_err()
        )
        .contains("missing UV"));
        assert!(format!(
            "{:#}",
            parse(&INPUT.replace("bitmap stone", "bitmap stone\nshadow 1")).unwrap_err()
        )
        .contains("shadow 1"));
    }
}
