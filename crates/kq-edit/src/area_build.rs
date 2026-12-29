//! Standalone native K1/K2 area (`ARE `) builder and round-trip extractor.

use kq_index::Game;
use odyssey_formats::gff::{ExoLocString, FieldValue as F, GffField, GffFile, GffStruct};
use serde::{Deserialize, Serialize};

use crate::{item::valid_resref, EditError, Result};

/// Area event script hooks stored on the `ARE ` root struct.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AreaScripts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_enter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_exit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_heartbeat: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_user_defined: Option<String>,
}

/// Optional area grass settings.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AreaGrass {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    #[serde(default)]
    pub density: f32,
    #[serde(default)]
    pub quad_size: f32,
    #[serde(default)]
    pub ambient: u32,
    #[serde(default)]
    pub diffuse: u32,
}

/// Area minimap calibration struct (`Map`).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AreaMapSpec {
    #[serde(default = "default_north_axis")]
    pub north_axis: i32,
    #[serde(default)]
    pub world_pt1_x: f32,
    #[serde(default)]
    pub world_pt1_y: f32,
    #[serde(default)]
    pub world_pt2_x: f32,
    #[serde(default)]
    pub world_pt2_y: f32,
    #[serde(default)]
    pub map_pt1_x: f32,
    #[serde(default)]
    pub map_pt1_y: f32,
    #[serde(default)]
    pub map_pt2_x: f32,
    #[serde(default)]
    pub map_pt2_y: f32,
    #[serde(default)]
    pub map_res_x: i32,
    #[serde(default = "default_map_zoom")]
    pub map_zoom: i32,
}

impl Default for AreaMapSpec {
    fn default() -> Self {
        Self {
            north_axis: default_north_axis(),
            world_pt1_x: 0.0,
            world_pt1_y: 0.0,
            world_pt2_x: 0.0,
            world_pt2_y: 0.0,
            map_pt1_x: 0.0,
            map_pt1_y: 0.0,
            map_pt2_x: 0.0,
            map_pt2_y: 0.0,
            map_res_x: 0,
            map_zoom: default_map_zoom(),
        }
    }
}

const fn default_north_axis() -> i32 {
    2
}

const fn default_map_zoom() -> i32 {
    1
}

const fn default_alpha_test() -> f32 {
    0.2
}

const fn default_fog_dist() -> f32 {
    10_000.0
}

/// Typed specification for authoring and inspecting a standalone `ARE ` resource.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AreaSpec {
    pub game: Game,
    pub tag: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comments: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rooms: Vec<String>,
    #[serde(default)]
    pub camera_style: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_env_map: Option<String>,
    #[serde(default)]
    pub flags: u32,
    #[serde(default)]
    pub sun_ambient_color: u32,
    #[serde(default)]
    pub sun_diffuse_color: u32,
    #[serde(default)]
    pub sun_fog_on: bool,
    #[serde(default = "default_fog_dist")]
    pub sun_fog_near: f32,
    #[serde(default = "default_fog_dist")]
    pub sun_fog_far: f32,
    #[serde(default)]
    pub sun_fog_color: u32,
    #[serde(default)]
    pub dynamic_ambient_color: u32,
    #[serde(default)]
    pub stealth_xp: bool,
    #[serde(default)]
    pub unescapable: bool,
    #[serde(default)]
    pub disable_transit: bool,
    #[serde(default = "default_alpha_test")]
    pub alpha_test: f32,
    #[serde(default)]
    pub scripts: AreaScripts,
    #[serde(default)]
    pub grass: AreaGrass,
    #[serde(default)]
    pub map: AreaMapSpec,
}

fn invalid(path: &str, expected: &str) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: expected.into(),
    }
}

fn add_fields(target: &mut GffStruct, labels: &[&str], value: F) {
    for label in labels {
        target.add_field(GffField::new(label, value.clone()));
    }
}

fn validate_latin1(path: &str, value: &str, allow_empty: bool) -> Result<()> {
    if (!allow_empty && value.trim().is_empty())
        || value.chars().any(|c| c == '\0' || u32::from(c) > 255)
    {
        return Err(invalid(
            path,
            if allow_empty {
                "Latin-1 text without NUL"
            } else {
                "nonempty Latin-1 text without NUL"
            },
        ));
    }
    Ok(())
}

fn opt_resref(path: &str, value: Option<&str>) -> Result<String> {
    match value {
        Some(raw) if !raw.is_empty() => {
            if !valid_resref(raw) {
                return Err(invalid(
                    path,
                    "nonempty ResRef of up to 16 ASCII letters, digits, or underscores",
                ));
            }
            Ok(raw.to_ascii_lowercase())
        }
        _ => Ok(String::new()),
    }
}

fn check_finite(path: &str, value: f32) -> Result<()> {
    if !value.is_finite() {
        return Err(invalid(path, "a finite float"));
    }
    Ok(())
}

/// Build a native K1 or K2 `ARE ` GFF file from an [`AreaSpec`].
pub fn build_area(spec: &AreaSpec) -> Result<GffFile> {
    validate_latin1("name", &spec.name, false)?;
    validate_latin1("tag", &spec.tag, true)?;
    validate_latin1("comments", &spec.comments, true)?;
    for (idx, room) in spec.rooms.iter().enumerate() {
        if !valid_resref(room) {
            return Err(invalid(
                &format!("rooms[{idx}]"),
                "nonempty room ResRef of up to 16 ASCII letters, digits, or underscores",
            ));
        }
    }
    check_finite("sun_fog_near", spec.sun_fog_near)?;
    check_finite("sun_fog_far", spec.sun_fog_far)?;
    check_finite("alpha_test", spec.alpha_test)?;
    check_finite("grass.density", spec.grass.density)?;
    check_finite("grass.quad_size", spec.grass.quad_size)?;
    for (label, value) in [
        ("map.world_pt1_x", spec.map.world_pt1_x),
        ("map.world_pt1_y", spec.map.world_pt1_y),
        ("map.world_pt2_x", spec.map.world_pt2_x),
        ("map.world_pt2_y", spec.map.world_pt2_y),
        ("map.map_pt1_x", spec.map.map_pt1_x),
        ("map.map_pt1_y", spec.map.map_pt1_y),
        ("map.map_pt2_x", spec.map.map_pt2_x),
        ("map.map_pt2_y", spec.map.map_pt2_y),
    ] {
        check_finite(label, value)?;
    }

    let default_env_map = opt_resref("default_env_map", spec.default_env_map.as_deref())?;
    let grass_tex = opt_resref("grass.texture", spec.grass.texture.as_deref())?;
    let on_enter = opt_resref("scripts.on_enter", spec.scripts.on_enter.as_deref())?;
    let on_exit = opt_resref("scripts.on_exit", spec.scripts.on_exit.as_deref())?;
    let on_heartbeat = opt_resref("scripts.on_heartbeat", spec.scripts.on_heartbeat.as_deref())?;
    let on_user_defined = opt_resref(
        "scripts.on_user_defined",
        spec.scripts.on_user_defined.as_deref(),
    )?;

    let mut file = GffFile::new_file("ARE ", "area.are");
    let root = &mut file.root;
    let mut name = ExoLocString::new(u32::MAX);
    name.add_string(0, &spec.name)?;
    add_fields(root, &["Name"], F::ExoLocString(name));
    add_fields(root, &["Tag"], F::ExoString(spec.tag.clone()));
    add_fields(root, &["Comments"], F::ExoString(spec.comments.clone()));

    let rooms = spec
        .rooms
        .iter()
        .map(|room_name| {
            let mut room = GffStruct::new();
            add_fields(
                &mut room,
                &["RoomName"],
                F::ExoString(room_name.to_ascii_lowercase()),
            );
            add_fields(&mut room, &["EnvAudio"], F::Int(0));
            add_fields(&mut room, &["AmbientScale"], F::Float(1.0));
            if spec.game == Game::K2 {
                add_fields(&mut room, &["DisableWeather"], F::Byte(0));
                add_fields(&mut room, &["ForceRating"], F::Int(0));
            }
            room
        })
        .collect();
    add_fields(root, &["Rooms"], F::List(rooms));
    add_fields(root, &["Expansion_List"], F::List(Vec::new()));
    add_fields(root, &["CameraStyle"], F::Int(spec.camera_style));
    add_fields(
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
    add_fields(root, &["AlphaTest"], F::Float(spec.alpha_test));
    add_fields(root, &["SunFogNear"], F::Float(spec.sun_fog_near));
    add_fields(root, &["SunFogFar"], F::Float(spec.sun_fog_far));
    add_fields(root, &["Grass_Density"], F::Float(spec.grass.density));
    add_fields(root, &["Grass_QuadSize"], F::Float(spec.grass.quad_size));
    add_fields(
        root,
        &[
            "MoonFogNear",
            "MoonFogFar",
            "Grass_Prob_LL",
            "Grass_Prob_LR",
            "Grass_Prob_UL",
            "Grass_Prob_UR",
        ],
        F::Float(0.0),
    );
    add_fields(root, &["Flags"], F::Dword(spec.flags));
    add_fields(root, &["SunAmbientColor"], F::Dword(spec.sun_ambient_color));
    add_fields(root, &["SunDiffuseColor"], F::Dword(spec.sun_diffuse_color));
    add_fields(root, &["SunFogColor"], F::Dword(spec.sun_fog_color));
    add_fields(
        root,
        &["DynAmbientColor"],
        F::Dword(spec.dynamic_ambient_color),
    );
    add_fields(root, &["Grass_Ambient"], F::Dword(spec.grass.ambient));
    add_fields(root, &["Grass_Diffuse"], F::Dword(spec.grass.diffuse));
    add_fields(
        root,
        &[
            "MoonAmbientColor",
            "MoonDiffuseColor",
            "MoonFogColor",
            "StealthXPLoss",
            "StealthXPMax",
            "Version",
        ],
        F::Dword(0),
    );
    add_fields(root, &["SunFogOn"], F::Byte(u8::from(spec.sun_fog_on)));
    add_fields(
        root,
        &["StealthXPEnabled"],
        F::Byte(u8::from(spec.stealth_xp)),
    );
    add_fields(root, &["Unescapable"], F::Byte(u8::from(spec.unescapable)));
    add_fields(
        root,
        &["DisableTransit"],
        F::Byte(u8::from(spec.disable_transit)),
    );
    add_fields(
        root,
        &[
            "DayNightCycle",
            "IsNight",
            "LightingScheme",
            "MoonFogOn",
            "MoonShadows",
            "NoHangBack",
            "NoRest",
            "PlayerOnly",
            "PlayerVsPlayer",
            "ShadowOpacity",
            "SunShadows",
        ],
        F::Byte(0),
    );
    add_fields(root, &["LoadScreenID"], F::Word(0));
    add_fields(root, &["DefaultEnvMap"], F::ResRef(default_env_map));
    add_fields(root, &["Grass_TexName"], F::ResRef(grass_tex));
    add_fields(root, &["OnEnter"], F::ResRef(on_enter));
    add_fields(root, &["OnExit"], F::ResRef(on_exit));
    add_fields(root, &["OnHeartbeat"], F::ResRef(on_heartbeat));
    add_fields(root, &["OnUserDefined"], F::ResRef(on_user_defined));
    if spec.game == Game::K2 {
        add_fields(root, &["Grass_Emissive"], F::Dword(0));
    }
    add_fields(
        root,
        &["ChanceLightning", "ChanceRain", "ChanceSnow"],
        F::Int(0),
    );
    if spec.game == Game::K2 {
        add_fields(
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
    add_fields(&mut map, &["MapZoom"], F::Int(spec.map.map_zoom));
    add_fields(&mut map, &["MapResX"], F::Int(spec.map.map_res_x));
    add_fields(&mut map, &["NorthAxis"], F::Int(spec.map.north_axis));
    add_fields(&mut map, &["MapPt1X"], F::Float(spec.map.map_pt1_x));
    add_fields(&mut map, &["MapPt1Y"], F::Float(spec.map.map_pt1_y));
    add_fields(&mut map, &["MapPt2X"], F::Float(spec.map.map_pt2_x));
    add_fields(&mut map, &["MapPt2Y"], F::Float(spec.map.map_pt2_y));
    add_fields(&mut map, &["WorldPt1X"], F::Float(spec.map.world_pt1_x));
    add_fields(&mut map, &["WorldPt1Y"], F::Float(spec.map.world_pt1_y));
    add_fields(&mut map, &["WorldPt2X"], F::Float(spec.map.world_pt2_x));
    add_fields(&mut map, &["WorldPt2Y"], F::Float(spec.map.world_pt2_y));
    add_fields(root, &["Map"], F::Struct(map));

    Ok(file)
}

fn loc_english(node: &GffStruct, label: &str) -> String {
    match node.field(label).map(|f| &f.value) {
        Some(F::ExoLocString(loc)) => loc
            .substrings
            .iter()
            .find(|s| s.string_id == 0)
            .or_else(|| loc.substrings.first())
            .map(|s| s.text.clone())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

fn opt_resref_field(node: &GffStruct, label: &str) -> Option<String> {
    match node.field(label).map(|f| &f.value) {
        Some(F::ResRef(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn byte_bool(node: &GffStruct, label: &str) -> bool {
    matches!(node.field(label).map(|f| &f.value), Some(F::Byte(v)) if *v != 0)
}

fn dword_or(node: &GffStruct, label: &str, default: u32) -> u32 {
    match node.field(label).map(|f| &f.value) {
        Some(F::Dword(v)) => *v,
        _ => default,
    }
}

fn int_or(node: &GffStruct, label: &str, default: i32) -> i32 {
    match node.field(label).map(|f| &f.value) {
        Some(F::Int(v)) => *v,
        _ => default,
    }
}

fn float_or(node: &GffStruct, label: &str, default: f32) -> f32 {
    match node.field(label).map(|f| &f.value) {
        Some(F::Float(v)) => *v,
        _ => default,
    }
}

fn string_or(node: &GffStruct, label: &str) -> String {
    match node.field(label).map(|f| &f.value) {
        Some(F::ExoString(s)) => s.clone(),
        _ => String::new(),
    }
}

/// Extract an [`AreaSpec`] from an existing native `ARE ` GFF file for round-trip editing.
pub fn extract_area(gff: &GffFile, game: Game) -> Result<AreaSpec> {
    if gff.type_name().trim() != "ARE" {
        return Err(EditError::TypeMismatch {
            path: "ARE".into(),
            message: format!("expected ARE GFF, found {:?}", gff.type_name().trim()),
        });
    }
    let root = &gff.root;
    let rooms = match root.field("Rooms").map(|f| &f.value) {
        Some(F::List(items)) => items
            .iter()
            .filter_map(|item| match item.field("RoomName").map(|f| &f.value) {
                Some(F::ExoString(s)) if !s.is_empty() => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let map = match root.field("Map").map(|f| &f.value) {
        Some(F::Struct(m)) => AreaMapSpec {
            north_axis: int_or(m, "NorthAxis", default_north_axis()),
            world_pt1_x: float_or(m, "WorldPt1X", 0.0),
            world_pt1_y: float_or(m, "WorldPt1Y", 0.0),
            world_pt2_x: float_or(m, "WorldPt2X", 0.0),
            world_pt2_y: float_or(m, "WorldPt2Y", 0.0),
            map_pt1_x: float_or(m, "MapPt1X", 0.0),
            map_pt1_y: float_or(m, "MapPt1Y", 0.0),
            map_pt2_x: float_or(m, "MapPt2X", 0.0),
            map_pt2_y: float_or(m, "MapPt2Y", 0.0),
            map_res_x: int_or(m, "MapResX", 0),
            map_zoom: int_or(m, "MapZoom", default_map_zoom()),
        },
        _ => AreaMapSpec::default(),
    };
    Ok(AreaSpec {
        game,
        tag: string_or(root, "Tag"),
        name: loc_english(root, "Name"),
        comments: string_or(root, "Comments"),
        rooms,
        camera_style: int_or(root, "CameraStyle", 0),
        default_env_map: opt_resref_field(root, "DefaultEnvMap"),
        flags: dword_or(root, "Flags", 0),
        sun_ambient_color: dword_or(root, "SunAmbientColor", 0),
        sun_diffuse_color: dword_or(root, "SunDiffuseColor", 0),
        sun_fog_on: byte_bool(root, "SunFogOn"),
        sun_fog_near: float_or(root, "SunFogNear", default_fog_dist()),
        sun_fog_far: float_or(root, "SunFogFar", default_fog_dist()),
        sun_fog_color: dword_or(root, "SunFogColor", 0),
        dynamic_ambient_color: dword_or(root, "DynAmbientColor", 0),
        stealth_xp: byte_bool(root, "StealthXPEnabled"),
        unescapable: byte_bool(root, "Unescapable"),
        disable_transit: byte_bool(root, "DisableTransit"),
        alpha_test: float_or(root, "AlphaTest", default_alpha_test()),
        scripts: AreaScripts {
            on_enter: opt_resref_field(root, "OnEnter"),
            on_exit: opt_resref_field(root, "OnExit"),
            on_heartbeat: opt_resref_field(root, "OnHeartbeat"),
            on_user_defined: opt_resref_field(root, "OnUserDefined"),
        },
        grass: AreaGrass {
            texture: opt_resref_field(root, "Grass_TexName"),
            density: float_or(root, "Grass_Density", 0.0),
            quad_size: float_or(root, "Grass_QuadSize", 0.0),
            ambient: dword_or(root, "Grass_Ambient", 0),
            diffuse: dword_or(root, "Grass_Diffuse", 0),
        },
        map,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_build_and_extract_round_trip_for_k1_and_k2() {
        for game in [Game::K1, Game::K2] {
            let spec = AreaSpec {
                game,
                tag: "cantina_main".into(),
                name: "Upper Cantina".into(),
                comments: "Authored via kq area-build".into(),
                rooms: vec!["cant_a".into(), "cant_b".into()],
                camera_style: 3,
                default_env_map: Some("env_cant".into()),
                flags: 0x05,
                sun_ambient_color: 0x0040_5060,
                sun_diffuse_color: 0x0080_90a0,
                sun_fog_on: true,
                sun_fog_near: 12.5,
                sun_fog_far: 95.0,
                sun_fog_color: 0x0010_2030,
                dynamic_ambient_color: 0x0022_3344,
                stealth_xp: true,
                unescapable: true,
                disable_transit: true,
                alpha_test: 0.35,
                scripts: AreaScripts {
                    on_enter: Some("a_enter".into()),
                    on_exit: Some("a_exit".into()),
                    on_heartbeat: Some("a_hb".into()),
                    on_user_defined: Some("a_ud".into()),
                },
                grass: AreaGrass {
                    texture: Some("grs_tx".into()),
                    density: 1.5,
                    quad_size: 2.0,
                    ambient: 0x0011_2233,
                    diffuse: 0x0044_5566,
                },
                map: AreaMapSpec {
                    north_axis: 1,
                    world_pt1_x: -10.0,
                    world_pt1_y: -20.0,
                    world_pt2_x: 30.0,
                    world_pt2_y: 40.0,
                    map_pt1_x: 0.1,
                    map_pt1_y: 0.2,
                    map_pt2_x: 0.8,
                    map_pt2_y: 0.9,
                    map_res_x: 256,
                    map_zoom: 2,
                },
            };
            let gff = build_area(&spec).unwrap();
            let bytes = gff.to_bytes().unwrap();
            let parsed = GffFile::parse(&bytes, "cantina.are").unwrap();
            let extracted = extract_area(&parsed, game).unwrap();
            assert_eq!(extracted, spec);
            assert_eq!(build_area(&extracted).unwrap().to_bytes().unwrap(), bytes);
        }
    }

    #[test]
    fn rejects_invalid_area_inputs() {
        let mut bad = AreaSpec {
            game: Game::K1,
            tag: "ok".into(),
            name: "Valid".into(),
            comments: String::new(),
            rooms: vec!["bad room".into()],
            camera_style: 0,
            default_env_map: None,
            flags: 0,
            sun_ambient_color: 0,
            sun_diffuse_color: 0,
            sun_fog_on: false,
            sun_fog_near: default_fog_dist(),
            sun_fog_far: default_fog_dist(),
            sun_fog_color: 0,
            dynamic_ambient_color: 0,
            stealth_xp: false,
            unescapable: false,
            disable_transit: false,
            alpha_test: default_alpha_test(),
            scripts: AreaScripts::default(),
            grass: AreaGrass::default(),
            map: AreaMapSpec::default(),
        };
        assert!(build_area(&bad).is_err());

        bad.rooms = vec!["room_a".into()];
        bad.sun_fog_near = f32::NAN;
        assert!(build_area(&bad).is_err());

        let not_are = GffFile::new_file("GIT ", "x.git");
        assert!(extract_area(&not_are, Game::K1).is_err());
    }
}
