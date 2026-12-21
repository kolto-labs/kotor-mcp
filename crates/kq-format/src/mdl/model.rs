//! In-memory MDL/MDX model — the interchange IR for ASCII, JSON, and binary.
//!
//! Field names and ASCII keywords follow the mdlops / Neverwinter Nights
//! text model dialect (see `ascii.rs`). JSON is a 1:1 serde of this tree.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn skip_empty_map(m: &BTreeMap<String, Property>) -> bool {
    m.is_empty()
}

fn skip_empty_vec<T>(v: &[T]) -> bool {
    v.is_empty()
}

fn skip_none<T>(v: &Option<T>) -> bool {
    v.is_none()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Quat {
    /// Convert a flat Odyssey orientation axis and angle in radians.
    pub fn from_axis_angle([x, y, z]: [f32; 3], angle: f32) -> Self {
        let length = x.hypot(y).hypot(z);
        if length == 0. {
            return Self::default();
        }
        let (sin, cos) = (angle * 0.5).sin_cos();
        Self {
            x: x / length * sin,
            y: y / length * sin,
            z: z / length * sin,
            w: cos,
        }
    }
}

impl Default for Quat {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Property {
    Number(f64),
    Text(String),
    List(Vec<Property>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    #[default]
    Dummy,
    Trimesh,
    Skin,
    Danglymesh,
    Aabb,
    Lightsaber,
    Light,
    Emitter,
    Reference,
    Camera,
}

impl NodeKind {
    pub fn parse(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "trimesh" => Self::Trimesh,
            "skin" => Self::Skin,
            "danglymesh" => Self::Danglymesh,
            "aabb" => Self::Aabb,
            "lightsaber" => Self::Lightsaber,
            "light" => Self::Light,
            "emitter" => Self::Emitter,
            "reference" => Self::Reference,
            "camera" => Self::Camera,
            _ => Self::Dummy,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dummy => "dummy",
            Self::Trimesh => "trimesh",
            Self::Skin => "skin",
            Self::Danglymesh => "danglymesh",
            Self::Aabb => "aabb",
            Self::Lightsaber => "lightsaber",
            Self::Light => "light",
            Self::Emitter => "emitter",
            Self::Reference => "reference",
            Self::Camera => "camera",
        }
    }

    pub fn from_flags(flags: u16) -> Self {
        const LIGHT: u16 = 0x0002;
        const EMITTER: u16 = 0x0004;
        const REFERENCE: u16 = 0x0010;
        const MESH: u16 = 0x0020;
        const SKIN: u16 = 0x0040;
        const DANGLY: u16 = 0x0100;
        const AABB: u16 = 0x0200;
        const SABER: u16 = 0x0800;
        if flags & SABER != 0 {
            Self::Lightsaber
        } else if flags & AABB != 0 {
            Self::Aabb
        } else if flags & DANGLY != 0 {
            Self::Danglymesh
        } else if flags & SKIN != 0 {
            Self::Skin
        } else if flags & EMITTER != 0 {
            Self::Emitter
        } else if flags & LIGHT != 0 {
            Self::Light
        } else if flags & REFERENCE != 0 {
            Self::Reference
        } else if flags & MESH != 0 {
            Self::Trimesh
        } else {
            // HEADER (0x0001), empty, or unknown bits — dummy is the safe node kind.
            Self::Dummy
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vertex {
    pub position: Vec3,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub normal: Option<Vec3>,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub uv: Option<Vec2>,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub uv2: Option<Vec2>,
}

/// Render geometry stored in an Odyssey Lightsaber node's dedicated arrays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LightsaberMesh {
    /// The two inverted mesh counters stored after the array offsets.
    /// Older JSON exports omit them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence_counters: Option<[u32; 2]>,
    /// Position, normal, and first UV channel in MDL storage order.
    pub vertices: Vec<Vertex>,
    /// Draw triangles indexed into the stored vertices.
    pub triangles: Vec<[u16; 3]>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub v1: i32,
    pub v2: i32,
    pub v3: i32,
    pub smooth: i32,
    pub t1: i32,
    pub t2: i32,
    pub t3: i32,
    pub material: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bone {
    pub index: i32,
    pub bone: i32,
    pub orientation: Quat,
    pub translation: Vec3,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Weight {
    pub influences: Vec<(String, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct UvAnimation {
    pub enabled: bool,
    pub direction: [f32; 2],
    pub jitter: f32,
    pub jitter_speed: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    #[serde(default, skip_serializing_if = "skip_none")]
    pub bmin: Option<Vec3>,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub bmax: Option<Vec3>,
    #[serde(default)]
    pub radius: f32,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub average: Option<Vec3>,
    #[serde(default)]
    pub area: f32,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub ambient: Option<Vec3>,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub diffuse: Option<Vec3>,
    #[serde(default)]
    pub transparencyhint: i32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bitmap: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lightmap: String,
    #[serde(default)]
    pub render: i32,
    #[serde(default)]
    pub shadow: i32,
    #[serde(default)]
    pub beaming: i32,
    #[serde(default)]
    pub backgroundgeometry: i32,
    #[serde(default)]
    pub rotatetexture: i32,
    #[serde(default)]
    pub lightmapped: i32,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub uv_animation: Option<UvAnimation>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub verts: Vec<Vertex>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub faces: Vec<Face>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub tverts: Vec<Vec2>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub tverts1: Vec<Vec2>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub bones: Vec<Bone>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub weights: Vec<Weight>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub constraints: Vec<f32>,
    #[serde(default)]
    pub displacement: f32,
    #[serde(default)]
    pub tightness: f32,
    #[serde(default)]
    pub period: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Light {
    #[serde(default)]
    pub flareradius: f32,
    #[serde(default)]
    pub lightpriority: i32,
    #[serde(default)]
    pub ambientonly: i32,
    #[serde(default)]
    pub ndynamictype: i32,
    #[serde(default)]
    pub affectdynamic: i32,
    #[serde(default)]
    pub shadow: i32,
    #[serde(default)]
    pub flare: i32,
    #[serde(default)]
    pub fadinglight: i32,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub flaresizes: Vec<f32>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub flarepositions: Vec<f32>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub flarecolorshifts: Vec<Vec3>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub texturenames: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Emitter {
    /// Wire byte after the fixed-width depth texture name.
    #[serde(default)]
    pub reserved_byte: u8,
    #[serde(default, skip_serializing_if = "skip_empty_map")]
    pub fields: BTreeMap<String, Property>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub refmodel: String,
    #[serde(default)]
    pub reattachable: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AabbNode {
    pub bmin: Vec3,
    pub bmax: Vec3,
    pub face: i32,
    pub most_significant: i32,
    pub left: i32,
    pub right: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Controller {
    pub name: String,
    #[serde(default)]
    pub controller_type: u32,
    #[serde(default)]
    pub bezier: bool,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub rows: Vec<ControllerRow>,
    /// Original Odyssey packed words in row order, for animation rotations only.
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub packed_orientation_words: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ControllerRow {
    pub time: f32,
    pub data: Vec<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub kind: NodeKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub parent: Option<String>,
    #[serde(default)]
    pub node_id: i32,
    pub position: Vec3,
    pub orientation: Quat,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub mesh: Option<Mesh>,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub saber: Option<LightsaberMesh>,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub light: Option<Light>,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub emitter: Option<Emitter>,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub reference: Option<Reference>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub aabb: Vec<AabbNode>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub controllers: Vec<Controller>,
    #[serde(default, skip_serializing_if = "skip_empty_map")]
    pub extras: BTreeMap<String, Property>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub children: Vec<Node>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub time: f32,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Animation {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub root_model: String,
    #[serde(default)]
    pub length: f32,
    #[serde(default)]
    pub transtime: f32,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub events: Vec<Event>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub nodes: Vec<Node>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub name: String,
    #[serde(default)]
    pub supermodel: String,
    #[serde(default)]
    pub classification: String,
    #[serde(default)]
    pub classification_unk1: i32,
    #[serde(default)]
    pub ignorefog: i32,
    #[serde(default)]
    pub compress_quaternions: i32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub headlink: String,
    #[serde(default)]
    pub animation_scale: f32,
    #[serde(default)]
    pub bmin: Vec3,
    #[serde(default)]
    pub bmax: Vec3,
    #[serde(default)]
    pub radius: f32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub filedependancy: String,
    #[serde(default)]
    pub game: String,
    #[serde(default, skip_serializing_if = "skip_none")]
    pub root: Option<Box<Node>>,
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub animations: Vec<Animation>,
    /// Non-fatal notes (missing MDX companion, clamped counts, etc.).
    #[serde(default, skip_serializing_if = "skip_empty_vec")]
    pub warnings: Vec<String>,
}

impl Model {
    pub fn node_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        if let Some(root) = &self.root {
            collect_names(root, &mut names);
        }
        names
    }

    pub fn animation_names(&self) -> Vec<String> {
        self.animations.iter().map(|a| a.name.clone()).collect()
    }
}

fn collect_names(node: &Node, out: &mut Vec<String>) {
    out.push(node.name.clone());
    for child in &node.children {
        collect_names(child, out);
    }
}

pub fn classification_from_byte(model_type: u8) -> &'static str {
    odyssey_formats::mdl::ModelClassification::from_byte(model_type)
        .map_or("unknown", odyssey_formats::mdl::ModelClassification::as_str)
}

const COMMON_CONTROLLERS: &[(u32, &str)] = &[
    (8, "position"),
    (20, "orientation"),
    (36, "scale"),
    (132, "alpha"),
];
const MESH_CONTROLLERS: &[(u32, &str)] = &[(100, "selfillumcolor")];

const LIGHT_CONTROLLERS: &[(u32, &str)] = &[
    (76, "color"),
    (88, "radius"),
    (96, "shadowradius"),
    (100, "verticaldisplacement"),
    (140, "multiplier"),
];

const EMITTER_CONTROLLERS: &[(u32, &str)] = &[
    (80, "alphaEnd"),
    (84, "alphaStart"),
    (88, "birthrate"),
    (92, "bounce_co"),
    (96, "combinetime"),
    (100, "drag"),
    (104, "fps"),
    (108, "frameEnd"),
    (112, "frameStart"),
    (116, "grav"),
    (120, "lifeExp"),
    (124, "mass"),
    (128, "p2p_bezier2"),
    (132, "p2p_bezier3"),
    (136, "particleRot"),
    (140, "randvel"),
    (144, "sizeStart"),
    (148, "sizeEnd"),
    (152, "sizeStart_y"),
    (156, "sizeEnd_y"),
    (160, "spread"),
    (164, "threshold"),
    (168, "velocity"),
    (172, "xsize"),
    (176, "ysize"),
    (180, "blurlength"),
    (184, "lightningDelay"),
    (188, "lightningRadius"),
    (192, "lightningScale"),
    (196, "lightningSubDiv"),
    (200, "lightningzigzag"),
    (216, "alphaMid"),
    (220, "percentStart"),
    (224, "percentMid"),
    (228, "percentEnd"),
    (232, "sizeMid"),
    (236, "sizeMid_y"),
    (240, "m_fRandomBirthRate"),
    (252, "targetsize"),
    (256, "numcontrolpts"),
    (260, "controlptradius"),
    (264, "controlptdelay"),
    (268, "tangentspread"),
    (272, "tangentlength"),
    (284, "colorMid"),
    (380, "colorEnd"),
    (392, "colorStart"),
    (502, "detonate"),
];

fn find_controller_name(table: &[(u32, &'static str)], type_id: u32) -> Option<&'static str> {
    table
        .iter()
        .find(|&&(id, _)| id == type_id)
        .map(|&(_, name)| name)
}

pub fn controller_name(node_flags: u16, type_id: u32) -> String {
    const LIGHT: u16 = 0x0002;
    const EMITTER: u16 = 0x0004;
    const MESH: u16 = 0x0020;
    for (flag, table) in [
        (EMITTER, EMITTER_CONTROLLERS),
        (LIGHT, LIGHT_CONTROLLERS),
        (MESH, MESH_CONTROLLERS),
    ] {
        if node_flags & flag != 0 {
            if let Some(name) = find_controller_name(table, type_id) {
                return name.into();
            }
        }
    }
    find_controller_name(COMMON_CONTROLLERS, type_id)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("controller_{type_id}"))
}

fn controllers_for_kind(kind: NodeKind) -> &'static [(u32, &'static str)] {
    match kind {
        NodeKind::Light => LIGHT_CONTROLLERS,
        NodeKind::Emitter => EMITTER_CONTROLLERS,
        NodeKind::Trimesh
        | NodeKind::Skin
        | NodeKind::Danglymesh
        | NodeKind::Aabb
        | NodeKind::Lightsaber => MESH_CONTROLLERS,
        _ => &[],
    }
}

pub(super) fn controller_name_for_kind(kind: NodeKind, type_id: u32) -> String {
    find_controller_name(controllers_for_kind(kind), type_id)
        .or_else(|| find_controller_name(COMMON_CONTROLLERS, type_id))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("controller_{type_id}"))
}

/// Resolve a controller name in the context of its node kind.
pub fn controller_id(kind: NodeKind, name: &str) -> Option<u32> {
    if let Some(id) = name.strip_prefix("controller_") {
        return id.parse().ok();
    }
    let table = controllers_for_kind(kind);
    table
        .iter()
        .find(|&&(_, label)| label.eq_ignore_ascii_case(name))
        .or_else(|| {
            // A node-specific controller may reuse a common ID with a different meaning.
            COMMON_CONTROLLERS.iter().find(|&&(id, label)| {
                label.eq_ignore_ascii_case(name) && find_controller_name(table, id).is_none()
            })
        })
        .map(|&(id, _)| id)
}

// Odyssey can store controllers in dummy animation nodes even if they target
// lights, emitters, or meshes. Leave ambiguous or absent targets unresolved.
pub(super) fn bind_dummy_animation_controllers(
    root: Option<&Node>,
    animations: &mut [Animation],
    mut resolve: impl FnMut(NodeKind, &mut Controller),
) {
    fn collect(node: &Node, kinds: &mut BTreeMap<String, Option<NodeKind>>) {
        if !node.name.is_empty() {
            kinds
                .entry(node.name.to_ascii_lowercase())
                .and_modify(|kind| {
                    if *kind != Some(node.kind) {
                        *kind = None;
                    }
                })
                .or_insert(Some(node.kind));
        }
        for child in &node.children {
            collect(child, kinds);
        }
    }

    fn visit(
        node: &mut Node,
        kinds: &BTreeMap<String, Option<NodeKind>>,
        resolve: &mut impl FnMut(NodeKind, &mut Controller),
    ) {
        if node.kind == NodeKind::Dummy && !node.controllers.is_empty() {
            if let Some(Some(kind)) = kinds.get(&node.name.to_ascii_lowercase()) {
                for controller in &mut node.controllers {
                    resolve(*kind, controller);
                }
            }
        }
        for child in &mut node.children {
            visit(child, kinds, resolve);
        }
    }

    if let Some(root) = root.filter(|_| !animations.is_empty()) {
        let mut kinds = BTreeMap::new();
        collect(root, &mut kinds);
        for animation in animations {
            for node in &mut animation.nodes {
                visit(node, &kinds, &mut resolve);
            }
        }
    }
}

#[cfg(test)]
mod emitter_json_tests {
    use super::Emitter;

    #[test]
    fn serializes_reserved_emitter_byte_for_lossless_json() {
        let source = Emitter {
            reserved_byte: 63,
            fields: Default::default(),
        };
        let json = serde_json::to_value(&source).unwrap();
        assert_eq!(json["reserved_byte"], 63);
        let decoded: Emitter = serde_json::from_value(json).unwrap();
        assert_eq!(decoded, source);
    }
}
