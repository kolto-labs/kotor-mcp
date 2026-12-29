//! Original Sky Study module resources. Empty script and list fields are intentional:
//! editors can populate them without changing their native Odyssey types.

use kq_index::Game;
use odyssey_formats::gff::{ExoLocString, FieldValue as F, GffField, GffFile, GffStruct};
use odyssey_formats::mdl::{
    encode_static_mesh, encode_static_mesh_with_lightmap, Edition, Lightmap, ModelBytes, Vertex,
};
use std::fs;
use std::path::Path;

use crate::camera::{camera_row, Camera};
use crate::creature::{build_blueprint, Blueprint};
use crate::encounter::point as encounter_point;
use crate::sound_emitter;
use crate::trigger::point as trigger_point;
use crate::walkmesh::{
    ObjectWalkmeshSource, ObjectWalkmeshTriangle, WalkmeshSource, WalkmeshTriangle,
};
use crate::{pack_directory, Result};

fn fields(target: &mut GffStruct, labels: &[&str], value: F) {
    for label in labels {
        target.add_field(GffField::new(label, value.clone()));
    }
}

fn localized(text: &str) -> Result<F> {
    let mut value = ExoLocString::new(u32::MAX);
    value.add_string(0, text)?;
    Ok(F::ExoLocString(value))
}

pub(super) fn fixture_character() -> Result<Vec<u8>> {
    let creature = build_blueprint(&Blueprint {
        resref: "study_visitor".into(),
        tag: "study_visitor".into(),
        name: "Study Visitor".into(),
        appearance: 0,
        faction: 0,
        race: 6,
        gender: 0,
        class: 0,
        level: 1,
        hit_points: 12,
        conversation: None,
        ..Default::default()
    })?;
    let mut file = GffFile::new_file("BIC ", "study_visitor.bic");
    file.root = creature.root;
    file.root
        .field_mut("IsPC")
        .expect("the creature builder supplies IsPC")
        .value = F::Byte(1);
    fields(&mut file.root, &["Experience"], F::Dword(0));
    fields(
        &mut file.root,
        &["Equip_ItemList", "FeatList", "ItemList"],
        F::List(Vec::new()),
    );
    Ok(file.to_bytes()?)
}

fn module_header(path: &str, name: &str, areas: &[&str]) -> Result<GffFile> {
    let mut file = GffFile::new_file("IFO ", path);
    let root = &mut file.root;
    fields(root, &["Mod_ID"], F::Void(vec![]));
    fields(root, &["Mod_Name"], localized(name)?);
    fields(
        root,
        &["Mod_Description"],
        F::ExoLocString(ExoLocString::new(u32::MAX)),
    );
    fields(
        root,
        &["Mod_Tag", "Mod_VO_ID", "Mod_Hak"],
        F::ExoString(String::new()),
    );
    let entry_area = match areas {
        [area] => *area,
        _ => "",
    };
    fields(root, &["Mod_Entry_Area"], F::ResRef(entry_area.into()));
    fields(
        root,
        &[
            "Mod_Entry_X",
            "Mod_Entry_Y",
            "Mod_Entry_Z",
            "Mod_Entry_Dir_Y",
        ],
        F::Float(0.0),
    );
    fields(root, &["Mod_Entry_Dir_X"], F::Float(1.0));
    let areas = areas
        .iter()
        .map(|name| {
            let mut area = GffStruct::new();
            area.type_id = 6;
            fields(&mut area, &["Area_Name"], F::ResRef((*name).into()));
            area
        })
        .collect();
    fields(root, &["Mod_Area_list"], F::List(areas));
    fields(
        root,
        &[
            "Mod_IsSaveGame",
            "Mod_DawnHour",
            "Mod_DuskHour",
            "Mod_MinPerHour",
            "Mod_StartDay",
            "Mod_StartHour",
            "Mod_StartMonth",
            "Mod_XPScale",
        ],
        F::Byte(0),
    );
    fields(root, &["Expansion_Pack"], F::Word(0));
    fields(root, &["Mod_StartYear", "Mod_Version"], F::Dword(0));
    fields(root, &["Mod_Creator_ID"], F::Int(0));
    fields(
        root,
        &[
            "Mod_OnAcquirItem",
            "Mod_OnActvtItem",
            "Mod_OnClientEntr",
            "Mod_OnClientLeav",
            "Mod_OnHeartbeat",
            "Mod_OnModLoad",
            "Mod_OnModStart",
            "Mod_OnPlrDeath",
            "Mod_OnPlrDying",
            "Mod_OnPlrLvlUp",
            "Mod_OnPlrRest",
            "Mod_OnSpawnBtnDn",
            "Mod_OnUnAqreItem",
            "Mod_OnUsrDefined",
            "Mod_StartMovie",
        ],
        F::ResRef(String::new()),
    );
    fields(
        root,
        &["Mod_CutSceneList", "Mod_Expan_List", "Mod_GVar_List"],
        F::List(vec![]),
    );

    Ok(file)
}

pub(super) fn fixture_ifo(path: &str, areas: &[&str]) -> Result<Vec<u8>> {
    let names: Vec<_> = areas.iter().map(|area| area.to_ascii_lowercase()).collect();
    let references: Vec<_> = names.iter().map(String::as_str).collect();
    Ok(module_header(path, "Fixture module", &references)?.to_bytes()?)
}

fn ifo() -> Result<Vec<u8>> {
    let mut file = module_header("module.ifo", "Sky Study", &["atrium"])?;
    let mut player = GffStruct::new();
    fields(&mut player, &["FirstName"], localized("Reed")?);
    fields(&mut player, &["Appearance_Type"], F::Word(0));
    fields(
        &mut player,
        &["HitPoints", "CurrentHitPoints", "MaxHitPoints"],
        F::Short(20),
    );
    fields(&mut player, &["IsPC"], F::Byte(1));
    fields(&mut file.root, &["Mod_PlayerList"], F::List(vec![player]));
    Ok(file.to_bytes()?)
}

pub(super) fn are(
    game: Game,
    path: &str,
    name: &str,
    room_names: &[String],
    camera_style: i32,
) -> Result<Vec<u8>> {
    let mut file = GffFile::new_file("ARE ", path);
    let root = &mut file.root;
    fields(root, &["Name"], localized(name)?);
    fields(root, &["Tag", "Comments"], F::ExoString(String::new()));
    let rooms = room_names
        .iter()
        .map(|name| {
            let mut room = GffStruct::new();
            fields(&mut room, &["RoomName"], F::ExoString(name.clone()));
            fields(&mut room, &["EnvAudio"], F::Int(0));
            fields(&mut room, &["AmbientScale"], F::Float(1.0));
            if game == Game::K2 {
                fields(&mut room, &["DisableWeather"], F::Byte(0));
                fields(&mut room, &["ForceRating"], F::Int(0));
            }
            room
        })
        .collect();
    fields(root, &["Rooms"], F::List(rooms));
    fields(root, &["Expansion_List"], F::List(vec![]));
    fields(root, &["CameraStyle"], F::Int(camera_style));
    fields(
        root,
        &[
            "Creator_ID",
            "ID",
            "ModListenCheck",
            "ModSpotCheck",
            "WindPower",
        ],
        F::Int(0),
    );
    fields(root, &["AlphaTest"], F::Float(0.2));
    fields(root, &["SunFogNear", "SunFogFar"], F::Float(10_000.0));
    fields(
        root,
        &[
            "MoonFogNear",
            "MoonFogFar",
            "Grass_Density",
            "Grass_QuadSize",
            "Grass_Prob_LL",
            "Grass_Prob_LR",
            "Grass_Prob_UL",
            "Grass_Prob_UR",
        ],
        F::Float(0.0),
    );
    fields(
        root,
        &[
            "DynAmbientColor",
            "Flags",
            "Grass_Ambient",
            "Grass_Diffuse",
            "MoonAmbientColor",
            "MoonDiffuseColor",
            "MoonFogColor",
            "StealthXPLoss",
            "StealthXPMax",
            "SunAmbientColor",
            "SunDiffuseColor",
            "SunFogColor",
            "Version",
        ],
        F::Dword(0),
    );
    fields(
        root,
        &[
            "DayNightCycle",
            "DisableTransit",
            "IsNight",
            "LightingScheme",
            "MoonFogOn",
            "MoonShadows",
            "NoHangBack",
            "NoRest",
            "PlayerOnly",
            "PlayerVsPlayer",
            "ShadowOpacity",
            "StealthXPEnabled",
            "SunFogOn",
            "SunShadows",
            "Unescapable",
        ],
        F::Byte(0),
    );
    fields(root, &["LoadScreenID"], F::Word(0));
    fields(
        root,
        &[
            "DefaultEnvMap",
            "Grass_TexName",
            "OnEnter",
            "OnExit",
            "OnHeartbeat",
            "OnUserDefined",
        ],
        F::ResRef(String::new()),
    );
    if game == Game::K2 {
        fields(root, &["Grass_Emissive"], F::Dword(0));
    }
    fields(
        root,
        &["ChanceLightning", "ChanceRain", "ChanceSnow"],
        F::Int(0),
    );
    if game == Game::K2 {
        fields(
            root,
            &[
                "DirtyARGBOne",
                "DirtyARGBTwo",
                "DirtyARGBThree",
                "DirtyFormulaOne",
                "DirtyFormulaTwo",
                "DirtyFormulaThre",
                "DirtyFuncOne",
                "DirtyFuncTwo",
                "DirtyFuncThree",
                "DirtySizeOne",
                "DirtySizeTwo",
                "DirtySizeThree",
            ],
            F::Int(0),
        );
    }
    let mut map = GffStruct::new();
    fields(&mut map, &["MapZoom"], F::Int(1));
    fields(&mut map, &["MapResX"], F::Int(0));
    fields(&mut map, &["NorthAxis"], F::Int(2));
    fields(
        &mut map,
        &[
            "MapPt1X",
            "MapPt1Y",
            "MapPt2X",
            "MapPt2Y",
            "WorldPt1X",
            "WorldPt1Y",
            "WorldPt2X",
            "WorldPt2Y",
        ],
        F::Float(0.0),
    );
    fields(root, &["Map"], F::Struct(map));
    Ok(file.to_bytes()?)
}

fn area_instances(path: &str) -> GffFile {
    let mut file = GffFile::new_file("GIT ", path);
    let root = &mut file.root;
    fields(root, &["UseTemplates"], F::Byte(1));
    let mut properties = GffStruct::new();
    properties.type_id = 100;
    fields(
        &mut properties,
        &[
            "AmbientSndDayVol",
            "AmbientSndDay",
            "AmbientSndNitVol",
            "AmbientSndNight",
            "EnvAudio",
            "MusicDay",
            "MusicNight",
            "MusicBattle",
            "MusicDelay",
        ],
        F::Int(0),
    );
    fields(root, &["AreaProperties"], F::Struct(properties));
    fields(
        root,
        &[
            "CameraList",
            "Creature List",
            "Door List",
            "Encounter List",
            "Placeable List",
            "SoundList",
            "StoreList",
            "WaypointList",
            "List",
        ],
        F::List(vec![]),
    );
    file
}

fn placed_creature(reference: &str) -> GffStruct {
    let mut object = GffStruct::new();
    object.type_id = 4;
    fields(
        &mut object,
        &["TemplateResRef"],
        F::ResRef(reference.into()),
    );
    fields(
        &mut object,
        &["XPosition", "YPosition", "ZPosition", "XOrientation"],
        F::Float(0.0),
    );
    fields(&mut object, &["YOrientation"], F::Float(1.0));
    object
}

fn placed_object(game: Game, reference: &str, door: bool) -> GffStruct {
    let mut object = GffStruct::new();
    object.type_id = if door { 8 } else { 9 };
    fields(
        &mut object,
        &["TemplateResRef"],
        F::ResRef(reference.into()),
    );
    fields(&mut object, &["X", "Y", "Z", "Bearing"], F::Float(0.0));
    if door {
        fields(
            &mut object,
            &["Tag", "LinkedTo"],
            F::ExoString(String::new()),
        );
        fields(&mut object, &["LinkedToModule"], F::ResRef(String::new()));
        fields(&mut object, &["LinkedToFlags"], F::Byte(0));
        fields(
            &mut object,
            &["TransitionDestin"],
            F::ExoLocString(ExoLocString::new(u32::MAX)),
        );
    }
    if game == Game::K2 {
        fields(&mut object, &["TweakColor"], F::Dword(0));
        fields(&mut object, &["UseTweakColor"], F::Byte(0));
    }
    object
}

fn fixture_polygon(count: usize) -> impl Iterator<Item = [f32; 3]> {
    // A deterministic non-collinear polygon without retail coordinates.
    (0..count).map(|i| {
        let x = i as f32 / 16.0;
        [x, x * x, 0.0]
    })
}

fn fixture_encounter(geometry: Option<usize>, spawns: Option<usize>) -> GffStruct {
    let mut entry = GffStruct::new();
    if geometry.is_none() && spawns.is_none() {
        return entry;
    }
    entry.type_id = 7;
    fields(&mut entry, &["TemplateResRef"], F::ResRef(String::new()));
    fields(
        &mut entry,
        &["XPosition", "YPosition", "ZPosition"],
        F::Float(0.0),
    );
    if let Some(count) = geometry {
        let vertices = fixture_polygon(count)
            .map(|vertex| encounter_point(1, vertex))
            .collect();
        fields(&mut entry, &["Geometry"], F::List(vertices));
    }
    if let Some(count) = spawns {
        let points = (0..count)
            .map(|_| {
                let mut spawn = encounter_point(2, [0.0; 3]);
                fields(&mut spawn, &["Orientation"], F::Float(0.0));
                spawn
            })
            .collect();
        fields(&mut entry, &["SpawnPointList"], F::List(points));
    }
    entry
}

fn fixture_trigger(geometry: Option<usize>, linked: bool) -> GffStruct {
    let mut entry = GffStruct::new();
    if geometry.is_none() && !linked {
        return entry;
    }
    entry.type_id = 1;
    fields(&mut entry, &["Tag"], F::ExoString(String::new()));
    fields(&mut entry, &["TemplateResRef"], F::ResRef(String::new()));
    fields(
        &mut entry,
        &[
            "XPosition",
            "YPosition",
            "ZPosition",
            "XOrientation",
            "YOrientation",
            "ZOrientation",
        ],
        F::Float(0.0),
    );
    if let Some(count) = geometry {
        fields(
            &mut entry,
            &["Geometry"],
            F::List(fixture_polygon(count).map(trigger_point).collect()),
        );
    }
    if linked {
        fields(&mut entry, &["LinkedToModule"], F::ResRef(String::new()));
        fields(&mut entry, &["LinkedTo"], F::ExoString(String::new()));
        fields(&mut entry, &["LinkedToFlags"], F::Byte(0));
    }
    entry
}

fn fixture_waypoint() -> GffStruct {
    let mut entry = GffStruct::new();
    entry.type_id = 5;
    fields(&mut entry, &["Appearance"], F::Byte(1));
    fields(&mut entry, &["HasMapNote", "MapNoteEnabled"], F::Byte(0));
    fields(
        &mut entry,
        &["Tag", "LinkedTo"],
        F::ExoString(String::new()),
    );
    fields(&mut entry, &["TemplateResRef"], F::ResRef(String::new()));
    fields(
        &mut entry,
        &["LocalizedName", "MapNote", "Description"],
        F::ExoLocString(ExoLocString::new(u32::MAX)),
    );
    fields(
        &mut entry,
        &["XPosition", "YPosition", "ZPosition", "XOrientation"],
        F::Float(0.0),
    );
    fields(&mut entry, &["YOrientation"], F::Float(1.0));
    entry
}

fn extend_fixture_placements(
    root: &mut GffStruct,
    shape: &super::retail_layout::ResourceCardinality,
    label: &str,
    make_row: impl Fn() -> GffStruct,
) {
    let path = format!("/Root/{label}");
    let Some(&count) = shape.gff_lists.get(&path) else {
        return;
    };
    let field = root
        .field_mut(label)
        .expect("fixture GIT has a native placement list");
    let F::List(rows) = &mut field.value else {
        unreachable!("fixture placement field is a list");
    };
    rows.extend((rows.len()..count).map(|index| {
        let prefix = format!("{path}[{index}]/");
        if shape
            .gff_fields
            .range(prefix.clone()..)
            .next()
            .is_some_and(|(path, _)| path.starts_with(&prefix))
        {
            make_row()
        } else {
            GffStruct::new()
        }
    }));
}

pub(super) fn fixture_git(
    game: Game,
    path: &str,
    instances: Option<&super::GitInstances>,
    shape: Option<&super::retail_layout::ResourceCardinality>,
) -> Result<Vec<u8>> {
    let mut file = area_instances(path);
    if let Some(instances) = instances {
        for (label, list) in [
            (
                "Creature List",
                instances
                    .creatures
                    .iter()
                    .map(|name| placed_creature(name))
                    .collect(),
            ),
            (
                "Door List",
                instances
                    .doors
                    .iter()
                    .map(|name| placed_object(game, name, true))
                    .collect(),
            ),
            (
                "Placeable List",
                instances
                    .placeables
                    .iter()
                    .map(|name| placed_object(game, name, false))
                    .collect(),
            ),
        ] {
            file.root
                .field_mut(label)
                .expect("fixture GIT has a typed instance list")
                .value = F::List(list);
        }
    }
    let mut triggers = Vec::new();
    if let Some(shape) = shape {
        extend_fixture_placements(&mut file.root, shape, "Door List", || {
            placed_object(game, "", true)
        });
        extend_fixture_placements(&mut file.root, shape, "Placeable List", || {
            placed_object(game, "", false)
        });
        extend_fixture_placements(&mut file.root, shape, "SoundList", || {
            sound_emitter::placement_row("", [0.0; 3])
        });
        extend_fixture_placements(&mut file.root, shape, "WaypointList", fixture_waypoint);
        if let Some(&count) = shape.gff_lists.get("/Root/CameraList") {
            let rows = (0..count)
                .map(|index| {
                    if !shape
                        .gff_fields
                        .contains_key(&format!("/Root/CameraList[{index}]/CameraID"))
                    {
                        return GffStruct::new();
                    }
                    camera_row(&Camera {
                        camera_id: 0,
                        position: [0.0; 3],
                        orientation: [0.0, 0.0, 0.0, 1.0],
                        field_of_view: 60.0,
                        height: 0.0,
                        pitch: 0.0,
                        mic_range: None,
                    })
                })
                .collect();
            file.root
                .field_mut("CameraList")
                .expect("fixture GIT has a camera list")
                .value = F::List(rows);
        }
        let encounters = &shape.gff_lists;
        if let Some(&count) = encounters.get("/Root/Encounter List") {
            let rows = (0..count)
                .map(|index| {
                    let path = format!("/Root/Encounter List[{index}]");
                    fixture_encounter(
                        encounters.get(&format!("{path}/Geometry")).copied(),
                        encounters.get(&format!("{path}/SpawnPointList")).copied(),
                    )
                })
                .collect();
            file.root
                .field_mut("Encounter List")
                .expect("fixture GIT has an encounter list")
                .value = F::List(rows);
        }
        if let Some(&count) = shape.gff_lists.get("/Root/TriggerList") {
            triggers = (0..count)
                .map(|index| {
                    let path = format!("/Root/TriggerList[{index}]");
                    fixture_trigger(
                        shape.gff_lists.get(&format!("{path}/Geometry")).copied(),
                        shape
                            .gff_fields
                            .contains_key(&format!("{path}/LinkedToFlags")),
                    )
                })
                .collect();
        }
    }
    fields(&mut file.root, &["TriggerList"], F::List(triggers));
    Ok(file.to_bytes()?)
}

fn git() -> Result<Vec<u8>> {
    let mut file = area_instances("atrium.git");
    let mut trigger = GffStruct::new();
    trigger.type_id = 1;
    trigger_fields(&mut trigger);
    fields(
        &mut trigger,
        &["TemplateResRef"],
        F::ResRef("study_gate".into()),
    );
    fields(
        &mut trigger,
        &["XPosition", "YPosition", "ZPosition"],
        F::Float(0.0),
    );
    let mut points = Vec::new();
    for (x, y) in [(3.0, -3.0), (5.0, -3.0), (5.0, 3.0), (3.0, 3.0)] {
        let mut point = GffStruct::new();
        point.type_id = 3;
        fields(&mut point, &["PointX"], F::Float(x));
        fields(&mut point, &["PointY"], F::Float(y));
        fields(&mut point, &["PointZ"], F::Float(0.0));
        points.push(point);
    }
    fields(&mut trigger, &["Geometry"], F::List(points));
    fields(&mut file.root, &["TriggerList"], F::List(vec![trigger]));
    Ok(file.to_bytes()?)
}

fn trigger_fields(trigger: &mut GffStruct) {
    fields(trigger, &["Tag"], F::ExoString("study_gate".into()));
    fields(trigger, &["ScriptOnEnter"], F::ResRef("study_cross".into()));
}

fn trigger_template() -> Result<Vec<u8>> {
    let mut file = GffFile::new_file("UTT ", "study_gate.utt");
    trigger_fields(&mut file.root);
    fields(
        &mut file.root,
        &["TemplateResRef"],
        F::ResRef("study_gate".into()),
    );
    fields(
        &mut file.root,
        &["LocalizedName"],
        localized("Study threshold")?,
    );
    fields(&mut file.root, &["Type"], F::Int(0));
    Ok(file.to_bytes()?)
}

/// Uncompressed 24-bit TGA, with the first BGR pixel at the lower left.
pub(super) fn texture(size: u8, pixel: impl Fn(u8, u8) -> [u8; 3]) -> Vec<u8> {
    tga(size.into(), size.into(), |x, y| pixel(x as u8, y as u8))
}

pub(super) fn tga(width: u16, height: u16, pixel: impl Fn(u16, u16) -> [u8; 3]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(18 + usize::from(width) * usize::from(height) * 3);
    bytes.extend([0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    bytes.extend(width.to_le_bytes());
    bytes.extend(height.to_le_bytes());
    bytes.extend([24, 0]);
    for y in 0..height {
        for x in 0..width {
            bytes.extend(pixel(x, y));
        }
    }
    bytes
}

const PLATFORM_VERTICES: [[f32; 3]; 4] = [
    [-12., -12., 0.],
    [12., -12., 0.],
    [12., 12., 0.],
    [-12., 12., 0.],
];
const PLATFORM_TRIANGLES: [[u16; 3]; 2] = [[0, 1, 2], [0, 2, 3]];

fn platform_walkmesh() -> Result<Vec<u8>> {
    WalkmeshSource {
        vertices: PLATFORM_VERTICES.to_vec(),
        triangles: PLATFORM_TRIANGLES
            .into_iter()
            .map(|vertices| WalkmeshTriangle {
                vertices: vertices.map(u32::from),
                material: 1,
                walkable: Some(true),
                transitions: [None; 3],
            })
            .collect(),
        position: [0.; 3],
    }
    .encode()
}

const FIXTURE_VERTICES: [[f32; 3]; 3] = [[-0.5, -0.5, 0.], [0.5, -0.5, 0.], [0., 0.5, 0.]];

pub(super) fn fixture_area_walkmesh() -> Result<Vec<u8>> {
    WalkmeshSource {
        vertices: FIXTURE_VERTICES.to_vec(),
        triangles: vec![WalkmeshTriangle {
            vertices: [0, 1, 2],
            material: 1,
            walkable: Some(true),
            transitions: [None; 3],
        }],
        position: [0.; 3],
    }
    .encode()
}

pub(super) fn fixture_object_walkmesh() -> Result<Vec<u8>> {
    ObjectWalkmeshSource {
        vertices: FIXTURE_VERTICES.to_vec(),
        triangles: vec![ObjectWalkmeshTriangle {
            vertices: [0, 1, 2],
            material: 7,
        }],
        relative_hooks: [[0.; 3]; 2],
        absolute_hooks: [[0.; 3]; 2],
        position: [0.; 3],
    }
    .encode()
}

pub(super) fn fixture_model(game: Game, name: &str) -> Result<ModelBytes> {
    let edition = match game {
        Game::K1 => Edition::K1,
        Game::K2 => Edition::K2,
    };
    let vertices = [
        Vertex {
            position: FIXTURE_VERTICES[0],
            normal: [0., 0., 1.],
            uv: [0., 0.],
        },
        Vertex {
            position: FIXTURE_VERTICES[1],
            normal: [0., 0., 1.],
            uv: [1., 0.],
        },
        Vertex {
            position: FIXTURE_VERTICES[2],
            normal: [0., 0., 1.],
            uv: [0.5, 1.],
        },
    ];
    Ok(encode_static_mesh(
        edition,
        name,
        "studytex",
        &vertices,
        &[[0, 1, 2]],
    )?)
}

fn study_meshes(game: Game) -> Result<(ModelBytes, ModelBytes)> {
    let edition = match game {
        Game::K1 => Edition::K1,
        Game::K2 => Edition::K2,
    };
    let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    let vertices = |positions: [[f32; 3]; 4]| -> [Vertex; 4] {
        std::array::from_fn(|index| Vertex {
            position: positions[index],
            normal: [0., 0., 1.],
            uv: uv[index],
        })
    };
    let platform = encode_static_mesh_with_lightmap(
        edition,
        "platform",
        "studytex",
        &vertices(PLATFORM_VERTICES),
        &PLATFORM_TRIANGLES,
        Lightmap {
            texture: "studylight",
            coordinates: &uv,
        },
    )?;
    let explorer = encode_static_mesh(
        edition,
        "explorer",
        "studytex",
        &vertices([
            [-0.5, -0.4, 0.],
            [0.5, -0.4, 0.],
            [0., 0.5, 0.],
            [0., 0., 2.],
        ]),
        &[[0, 1, 3], [1, 2, 3], [2, 0, 3], [2, 1, 0]],
    )?;
    Ok((platform, explorer))
}

pub(super) fn module(game: Game, scratch: &Path, camera_style: i32) -> Result<Vec<u8>> {
    let (platform, explorer) = study_meshes(game)?;
    let layout = odyssey_formats::lyt::LytFile {
        rooms: vec![odyssey_formats::lyt::Placement {
            model: "platform".into(),
            position: [0.0; 3],
        }],
        ..Default::default()
    }
    .to_bytes()?;
    let visibility = odyssey_formats::vis::VisFile {
        rooms: [("platform".into(), Default::default())].into(),
        ..Default::default()
    }
    .to_bytes()?;
    let members: &[(&str, &[u8])] = &[
        ("module.ifo", &ifo()?),
        (
            "atrium.are",
            &are(game, "atrium.are", "Sky Study", &[], camera_style)?,
        ),
        ("atrium.git", &git()?),
        ("study_gate.utt", &trigger_template()?),
        ("study_cross.ncs", &super::encounter::bytecode()),
        ("study_cross.nss", include_bytes!("study_cross.nss")),
        ("atrium.lyt", &layout),
        ("atrium.vis", &visibility),
        ("platform.mdl", &platform.mdl),
        ("platform.mdx", &platform.mdx),
        ("platform.wok", &platform_walkmesh()?),
        ("explorer.mdl", &explorer.mdl),
        ("explorer.mdx", &explorer.mdx),
    ];
    for (name, bytes) in members {
        fs::write(scratch.join(name), bytes)?;
    }
    let (mut bytes, count, warnings) = pack_directory(scratch, Path::new("study.mod"))?;
    if count != members.len() || !warnings.is_empty() {
        return Err(crate::EditError::Format(format!(
            "incomplete Sky Study module ({count} members): {warnings:?}"
        )));
    }
    super::clear_archive_build_date(&mut bytes, odyssey_formats::erf::ArchiveKind::Mod);
    Ok(bytes)
}
