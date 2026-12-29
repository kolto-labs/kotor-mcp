//! Build native K1/K2 module scaffolding (`IFO`, `ARE`, `GIT`, `LYT`, `VIS`)
//! from a typed JSON specification.

use std::collections::BTreeSet;

use kq_index::Game;
use odyssey_formats::gff::{ExoLocString, FieldValue as F, GffField, GffFile, GffStruct};
use odyssey_formats::lyt::{LytFile, Placement};
use odyssey_formats::vis::VisFile;
use serde::{Deserialize, Serialize};

use crate::{EditError, Result};

/// One room placement and its optional explicit VIS visibility list.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleRoomSpec {
    pub model: String,
    pub position: [f32; 3],
    /// When omitted (`None`), every room can see every other room.
    /// When provided (`Some`), only the listed rooms (plus itself) are visible.
    #[serde(default)]
    pub visible: Option<Vec<String>>,
}

/// Typed specification for generating a playable-layout K1 or K2 module.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleSpec {
    pub game: Game,
    pub area: String,
    pub name: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub entry_position: [f32; 3],
    #[serde(default)]
    pub entry_bearing_deg: f32,
    pub rooms: Vec<ModuleRoomSpec>,
    #[serde(default)]
    pub camera_style: i32,
    #[serde(default)]
    pub on_enter: Option<String>,
    #[serde(default)]
    pub on_exit: Option<String>,
    #[serde(default)]
    pub on_heartbeat: Option<String>,
    #[serde(default)]
    pub on_user_defined: Option<String>,
    #[serde(default)]
    pub on_mod_load: Option<String>,
    #[serde(default)]
    pub on_client_enter: Option<String>,
    #[serde(default)]
    pub default_env_map: Option<String>,
}

/// Encoded native resource bytes for a scaffolded module.
#[derive(Debug, Clone)]
pub struct ModuleFiles {
    pub game: Game,
    pub area: String,
    pub rooms: Vec<String>,
    pub ifo: Vec<u8>,
    pub are: Vec<u8>,
    pub git: Vec<u8>,
    pub lyt: Vec<u8>,
    pub vis: Vec<u8>,
}

impl ModuleFiles {
    /// Return `(filename, bytes)` pairs in deterministic order.
    pub fn entries(&self) -> [(String, &[u8]); 5] {
        [
            ("module.ifo".to_string(), self.ifo.as_slice()),
            (format!("{}.are", self.area), self.are.as_slice()),
            (format!("{}.git", self.area), self.git.as_slice()),
            (format!("{}.lyt", self.area), self.lyt.as_slice()),
            (format!("{}.vis", self.area), self.vis.as_slice()),
        ]
    }
}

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

fn validate_resref(path: &str, value: &str) -> Result<String> {
    if value.is_empty()
        || value.len() > 16
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err(EditError::InvalidValue {
            path: path.into(),
            expected_type: "nonempty ResRef of up to 16 ASCII letters, digits, or underscores"
                .into(),
        });
    }
    Ok(value.to_ascii_lowercase())
}

fn optional_resref(path: &str, value: Option<&str>) -> Result<String> {
    match value {
        Some(raw) if !raw.is_empty() => validate_resref(path, raw),
        _ => Ok(String::new()),
    }
}

fn validate_latin1(path: &str, value: &str, allow_empty: bool) -> Result<()> {
    if (!allow_empty && value.trim().is_empty())
        || value.chars().any(|c| c == '\0' || u32::from(c) > 255)
    {
        return Err(EditError::InvalidValue {
            path: path.into(),
            expected_type: if allow_empty {
                "Latin-1 text without NUL".into()
            } else {
                "nonempty Latin-1 text without NUL".into()
            },
        });
    }
    Ok(())
}

fn validate_vec3(path: &str, value: [f32; 3]) -> Result<()> {
    if !value.into_iter().all(f32::is_finite) {
        return Err(EditError::InvalidValue {
            path: path.into(),
            expected_type: "three finite floats".into(),
        });
    }
    Ok(())
}

/// Validate a `ModuleSpec` and encode native `IFO`, `ARE`, `GIT`, `LYT`, and `VIS` bytes.
pub fn build_module_files(spec: &ModuleSpec) -> Result<ModuleFiles> {
    let area = validate_resref("area", &spec.area)?;
    validate_latin1("name", &spec.name, false)?;
    validate_latin1("tag", &spec.tag, true)?;
    validate_vec3("entry_position", spec.entry_position)?;
    if !spec.entry_bearing_deg.is_finite() {
        return Err(EditError::InvalidValue {
            path: "entry_bearing_deg".into(),
            expected_type: "finite angle in degrees".into(),
        });
    }
    if spec.rooms.is_empty() {
        return Err(EditError::InvalidValue {
            path: "rooms".into(),
            expected_type: "at least one room placement".into(),
        });
    }

    let on_enter = optional_resref("on_enter", spec.on_enter.as_deref())?;
    let on_exit = optional_resref("on_exit", spec.on_exit.as_deref())?;
    let on_heartbeat = optional_resref("on_heartbeat", spec.on_heartbeat.as_deref())?;
    let on_user_defined = optional_resref("on_user_defined", spec.on_user_defined.as_deref())?;
    let on_mod_load = optional_resref("on_mod_load", spec.on_mod_load.as_deref())?;
    let on_client_enter = optional_resref("on_client_enter", spec.on_client_enter.as_deref())?;
    let default_env_map = optional_resref("default_env_map", spec.default_env_map.as_deref())?;

    let mut room_names = Vec::with_capacity(spec.rooms.len());
    let mut room_set = BTreeSet::new();
    let mut layout = LytFile::default();
    for (idx, room) in spec.rooms.iter().enumerate() {
        let model = validate_resref(&format!("rooms[{idx}].model"), &room.model)?;
        validate_vec3(&format!("rooms[{idx}].position"), room.position)?;
        if !room_set.insert(model.clone()) {
            return Err(EditError::Schema(format!(
                "duplicate room model {model:?} ignoring ASCII case"
            )));
        }
        layout.rooms.push(Placement {
            model: model.clone(),
            position: room.position,
        });
        room_names.push(model);
    }

    let mut visibility = VisFile::default();
    for (idx, (room, model)) in spec.rooms.iter().zip(&room_names).enumerate() {
        let mut targets = BTreeSet::new();
        targets.insert(model.clone());
        match &room.visible {
            None => {
                targets.extend(room_names.iter().cloned());
            }
            Some(explicit) => {
                for target in explicit {
                    let normalized = validate_resref(&format!("rooms[{idx}].visible"), target)?;
                    if !room_set.contains(&normalized) {
                        return Err(EditError::Schema(format!(
                            "unknown visibility target room {normalized:?} referenced by {model:?}"
                        )));
                    }
                    targets.insert(normalized);
                }
            }
        }
        visibility
            .rooms
            .insert(model.clone(), targets.into_iter().collect());
    }

    let ifo = build_ifo(
        &area,
        &spec.name,
        &spec.tag,
        spec.entry_position,
        spec.entry_bearing_deg,
        &on_mod_load,
        &on_client_enter,
    )?;
    let are = build_are(
        spec.game,
        &format!("{area}.are"),
        &spec.name,
        &spec.tag,
        &room_names,
        spec.camera_style,
        &default_env_map,
        &on_enter,
        &on_exit,
        &on_heartbeat,
        &on_user_defined,
    )?;
    let git = build_git(&format!("{area}.git"))?;
    let lyt = layout
        .to_bytes()
        .map_err(|err| EditError::Format(err.to_string()))?;
    let vis = visibility
        .to_bytes()
        .map_err(|err| EditError::Format(err.to_string()))?;

    Ok(ModuleFiles {
        game: spec.game,
        area,
        rooms: room_names,
        ifo,
        are,
        git,
        lyt,
        vis,
    })
}

fn build_ifo(
    area: &str,
    name: &str,
    tag: &str,
    entry_position: [f32; 3],
    entry_bearing_deg: f32,
    on_mod_load: &str,
    on_client_enter: &str,
) -> Result<Vec<u8>> {
    let mut file = GffFile::new_file("IFO ", "module.ifo");
    let root = &mut file.root;
    let rad = entry_bearing_deg.to_radians();
    fields(root, &["Mod_ID"], F::Void(vec![]));
    fields(root, &["Mod_Name"], localized(name)?);
    fields(
        root,
        &["Mod_Description"],
        F::ExoLocString(ExoLocString::new(u32::MAX)),
    );
    fields(root, &["Mod_Tag"], F::ExoString(tag.to_string()));
    fields(root, &["Mod_VO_ID", "Mod_Hak"], F::ExoString(String::new()));
    fields(root, &["Mod_Entry_Area"], F::ResRef(area.into()));
    fields(root, &["Mod_Entry_X"], F::Float(entry_position[0]));
    fields(root, &["Mod_Entry_Y"], F::Float(entry_position[1]));
    fields(root, &["Mod_Entry_Z"], F::Float(entry_position[2]));
    fields(root, &["Mod_Entry_Dir_X"], F::Float(rad.cos()));
    fields(root, &["Mod_Entry_Dir_Y"], F::Float(rad.sin()));

    let mut area_entry = GffStruct::new();
    area_entry.type_id = 6;
    fields(&mut area_entry, &["Area_Name"], F::ResRef(area.into()));
    fields(root, &["Mod_Area_list"], F::List(vec![area_entry]));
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
        &["Mod_OnClientEntr"],
        F::ResRef(on_client_enter.into()),
    );
    fields(root, &["Mod_OnModLoad"], F::ResRef(on_mod_load.into()));
    fields(
        root,
        &[
            "Mod_OnAcquirItem",
            "Mod_OnActvtItem",
            "Mod_OnClientLeav",
            "Mod_OnHeartbeat",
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
    Ok(file.to_bytes()?)
}

#[allow(clippy::too_many_arguments)]
fn build_are(
    game: Game,
    path: &str,
    name: &str,
    tag: &str,
    room_names: &[String],
    camera_style: i32,
    default_env_map: &str,
    on_enter: &str,
    on_exit: &str,
    on_heartbeat: &str,
    on_user_defined: &str,
) -> Result<Vec<u8>> {
    let mut file = GffFile::new_file("ARE ", path);
    let root = &mut file.root;
    fields(root, &["Name"], localized(name)?);
    fields(root, &["Tag"], F::ExoString(tag.to_string()));
    fields(root, &["Comments"], F::ExoString(String::new()));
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
    fields(root, &["DefaultEnvMap"], F::ResRef(default_env_map.into()));
    fields(root, &["Grass_TexName"], F::ResRef(String::new()));
    fields(root, &["OnEnter"], F::ResRef(on_enter.into()));
    fields(root, &["OnExit"], F::ResRef(on_exit.into()));
    fields(root, &["OnHeartbeat"], F::ResRef(on_heartbeat.into()));
    fields(root, &["OnUserDefined"], F::ResRef(on_user_defined.into()));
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

fn build_git(path: &str) -> Result<Vec<u8>> {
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
    Ok(file.to_bytes()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_spec(game: Game) -> ModuleSpec {
        ModuleSpec {
            game,
            area: "DockBay1".into(),
            name: "Docking Bay One".into(),
            tag: "dock_bay".into(),
            entry_position: [1.5, -2.0, 0.25],
            entry_bearing_deg: 90.0,
            rooms: vec![
                ModuleRoomSpec {
                    model: "Dock_A".into(),
                    position: [0.0, 0.0, 0.0],
                    visible: None,
                },
                ModuleRoomSpec {
                    model: "Dock_B".into(),
                    position: [12.0, 0.0, 0.0],
                    visible: Some(vec!["Dock_A".into()]),
                },
            ],
            camera_style: 1,
            on_enter: Some("k_on_enter".into()),
            on_exit: None,
            on_heartbeat: None,
            on_user_defined: None,
            on_mod_load: Some("k_mod_load".into()),
            on_client_enter: None,
            default_env_map: Some("env_dock".into()),
        }
    }

    #[test]
    fn builds_valid_k1_and_k2_module_resources() {
        for game in [Game::K1, Game::K2] {
            let files = build_module_files(&sample_spec(game)).unwrap();
            assert_eq!(files.area, "dockbay1");
            assert_eq!(files.rooms, ["dock_a", "dock_b"]);

            let ifo = GffFile::parse(&files.ifo, "module.ifo").unwrap();
            assert_eq!(ifo.type_name().trim(), "IFO");
            assert_eq!(
                ifo.root.field("Mod_Entry_Area").unwrap().value,
                F::ResRef("dockbay1".into())
            );
            assert_eq!(
                ifo.root.field("Mod_OnModLoad").unwrap().value,
                F::ResRef("k_mod_load".into())
            );

            let are = GffFile::parse(&files.are, "dockbay1.are").unwrap();
            assert_eq!(are.type_name().trim(), "ARE");
            assert_eq!(
                are.root.field("OnEnter").unwrap().value,
                F::ResRef("k_on_enter".into())
            );
            assert_eq!(are.root.field("Grass_Emissive").is_some(), game == Game::K2);
            assert_eq!(are.root.field("DirtyARGBOne").is_some(), game == Game::K2);

            let git = GffFile::parse(&files.git, "dockbay1.git").unwrap();
            assert_eq!(git.type_name().trim(), "GIT");
            for list in [
                "CameraList",
                "Creature List",
                "Door List",
                "Encounter List",
                "Placeable List",
                "SoundList",
                "StoreList",
                "WaypointList",
                "List",
            ] {
                assert!(matches!(
                    git.root.field(list).map(|f| &f.value),
                    Some(F::List(rows)) if rows.is_empty()
                ));
            }

            let lyt = LytFile::parse(&files.lyt).unwrap();
            let vis = VisFile::parse(&files.vis).unwrap();
            assert_eq!(lyt.rooms.len(), 2);
            assert_eq!(kq_format::layout::check(&lyt, &vis).missing, 0);
            let expected_vis = BTreeSet::from(["dock_a".to_string(), "dock_b".to_string()]);
            assert_eq!(vis.rooms["dock_a"], expected_vis);
            assert_eq!(vis.rooms["dock_b"], expected_vis);
        }
    }

    #[test]
    fn rejects_invalid_specs() {
        let mut bad = sample_spec(Game::K1);
        bad.rooms.clear();
        assert!(build_module_files(&bad).is_err());

        let mut bad = sample_spec(Game::K1);
        bad.rooms[1].visible = Some(vec!["missing".into()]);
        assert!(build_module_files(&bad).is_err());

        let mut bad = sample_spec(Game::K1);
        bad.rooms[1].model = "dock_a".into();
        assert!(build_module_files(&bad).is_err());

        let mut bad = sample_spec(Game::K1);
        bad.area = "this_name_is_far_too_long".into();
        assert!(build_module_files(&bad).is_err());

        let mut bad = sample_spec(Game::K1);
        bad.entry_position[0] = f32::NAN;
        assert!(build_module_files(&bad).is_err());
    }
}
