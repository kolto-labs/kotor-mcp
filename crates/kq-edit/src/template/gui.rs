//! Minimal original 800×600 panels. Named widgets satisfy the runtime's HUD
//! interface; each occupies one pixel so the world view stays unobstructed.

use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};

use crate::Result;

const ROOT: &str = "STUDY_PANEL";

pub(super) const RETICLES: &[&str] = &[
    "override/friendlyreticle.tga",
    "override/friendlyreticle2.tga",
    "override/hostilereticle.tga",
    "override/hostilereticle2.tga",
    "override/lbl_miscroll_f.tga",
    "override/lbl_miscroll_h.tga",
    "override/lbl_miscroll_hi.tga",
    "override/lbl_miarr_1.tga",
    "override/lbl_miarr_2.tga",
];

fn control(kind: i32, tag: &str, rect: [i32; 4]) -> GffStruct {
    let mut extent = GffStruct::new();
    for (field, value) in ["LEFT", "TOP", "WIDTH", "HEIGHT"].into_iter().zip(rect) {
        extent.add_field(GffField::new(field, F::Int(value)));
    }
    let mut control = GffStruct::new();
    control.add_field(GffField::new("CONTROLTYPE", F::Int(kind)));
    control.add_field(GffField::new("TAG", F::ExoString(tag.into())));
    control.add_field(GffField::new("EXTENT", F::Struct(extent)));
    control
}

pub(super) fn menu() -> Result<Vec<u8>> {
    let mut file = GffFile::new_file("GUI ", "menu.gui");
    file.root = control(2, ROOT, [0, 0, 800, 600]);
    file.root.type_id = u32::MAX;
    set_texture(&mut file.root, "BORDER", "study_sky");
    let widgets = [
        ("BTN_NEWGAME", 6, super::menu::START_RECT),
        ("BTN_EXIT", 6, super::menu::EXIT_RECT),
        ("BTN_LOADGAME", 6, [0; 4]),
        ("BTN_MOVIES", 6, [0; 4]),
        ("BTN_MUSIC", 6, [0; 4]),
        ("BTN_OPTIONS", 6, [0; 4]),
        ("BTN_WARP", 6, [0; 4]),
        ("LBL_3DVIEW", 4, [0, 0, 1, 1]),
        ("LBL_BW", 4, [0; 4]),
        ("LBL_GAMELOGO", 4, [0; 4]),
        ("LBL_LUCAS", 4, [0; 4]),
        ("LBL_MENUBG", 4, [0; 4]),
        ("LBL_NEWCONTENT", 4, [0; 4]),
        ("LB_MODULES", 11, [0; 4]),
    ];
    let mut controls = Vec::with_capacity(widgets.len());
    for (index, (tag, kind, rect)) in widgets.into_iter().enumerate() {
        let mut widget = control(kind, tag, rect);
        widget.add_field(GffField::new("ID", F::Int(index as i32 + 1)));
        widget.add_field(GffField::new("Obj_Parent", F::ExoString(ROOT.into())));
        match tag {
            "BTN_NEWGAME" => {
                set_texture(&mut widget, "BORDER", "study_start");
                set_texture(&mut widget, "HILIGHT", "study_start_h");
            }
            "BTN_EXIT" => {
                set_texture(&mut widget, "BORDER", "study_exit");
                set_texture(&mut widget, "HILIGHT", "study_exit_h");
            }
            _ => {}
        }
        controls.push(widget);
    }
    file.root
        .add_field(GffField::new("CONTROLS", F::List(controls)));
    Ok(file.to_bytes()?)
}

fn set_texture(widget: &mut GffStruct, field: &str, texture: &str) {
    let mut border = GffStruct::new();
    border.add_field(GffField::new("FILL", F::ResRef(texture.into())));
    border.add_field(GffField::new("COLOR", F::Position([1.0; 3])));
    widget.add_field(GffField::new(field, F::Struct(border)));
}

pub(super) fn panel(widgets: &[(&str, i32)]) -> Result<Vec<u8>> {
    let mut file = GffFile::new_file("GUI ", "panel.gui");
    file.root = control(2, ROOT, [0, 0, 800, 600]);
    file.root.type_id = u32::MAX;
    let mut controls = Vec::with_capacity(widgets.len());
    for (index, &(tag, kind)) in widgets.iter().enumerate() {
        let i = index as i32;
        let mut widget = control(kind, tag, [i % 32 * 2, 550 + i / 32 * 2, 1, 1]);
        widget.add_field(GffField::new("ID", F::Int(i + 1)));
        widget.add_field(GffField::new("Obj_Parent", F::ExoString(ROOT.into())));
        if kind == 11 {
            let item = control(6, "FIXTURE_LIST_ITEM", [0, 0, 1, 1]);
            widget.add_field(GffField::new("PROTOITEM", F::Struct(item)));
        }
        controls.push(widget);
    }
    file.root
        .add_field(GffField::new("CONTROLS", F::List(controls)));
    Ok(file.to_bytes()?)
}

/// Original dialogue layout for the starter area, using its generated font.
pub(super) fn dialogue() -> Result<Vec<u8>> {
    let mut file = GffFile::new_file("GUI ", "dialog.gui");
    file.root = control(2, ROOT, [0, 450, 800, 150]);
    file.root.type_id = u32::MAX;

    let mut text = GffStruct::new();
    text.add_field(GffField::new("FONT", F::ResRef("dialogfont16x16".into())));
    text.add_field(GffField::new("STRREF", F::Int(-1)));
    text.add_field(GffField::new("COLOR", F::Position([1.0; 3])));

    let mut message = control(4, "LBL_MESSAGE", [32, 0, 736, 42]);
    message.add_field(GffField::new("ID", F::Int(1)));
    message.add_field(GffField::new("Obj_Parent", F::ExoString(ROOT.into())));
    message.add_field(GffField::new("TEXT", F::Struct(text.clone())));

    // reone routes reply hit coordinates relative to the panel origin.
    let mut replies = control(11, "LB_REPLIES", [32, 0, 736, 96]);
    replies.add_field(GffField::new("ID", F::Int(2)));
    replies.add_field(GffField::new("Obj_Parent", F::ExoString(ROOT.into())));
    let mut item = control(6, "STUDY_REPLY", [0, 0, 736, 24]);
    item.add_field(GffField::new("TEXT", F::Struct(text)));
    replies.add_field(GffField::new("PROTOITEM", F::Struct(item)));
    file.root
        .add_field(GffField::new("CONTROLS", F::List(vec![message, replies])));
    Ok(file.to_bytes()?)
}

pub(super) fn fixture_panel_roles(filename: &str) -> Option<&'static [(&'static str, i32)]> {
    match filename.to_ascii_lowercase().as_str() {
        "saveload.gui" | "saveload_p.gui" => Some(SAVE_LOAD),
        "loadscreen.gui" | "loadscreen_p.gui" => Some(LOADING_SCREEN),
        _ => None,
    }
}

pub(super) fn name_fixture_controls(file: &mut GffFile, filename: &str) -> Result<()> {
    let roles = fixture_panel_roles(filename);
    let root_tag = if roles.is_some() {
        ROOT
    } else {
        "KQ_FIXTURE_PLACEHOLDER"
    };
    file.root.type_id = u32::MAX;
    file.root
        .add_field(GffField::new("TAG", F::ExoString(root_tag.into())));
    let Some(F::List(controls)) = file
        .root
        .field_mut("CONTROLS")
        .map(|field| &mut field.value)
    else {
        return if roles.is_some() {
            Err(crate::EditError::Format(
                "projected panel has no control list".into(),
            ))
        } else {
            Ok(())
        };
    };
    let mut assigned = vec![None; controls.len()];
    for &(tag, kind) in roles.unwrap_or_default() {
        let index = controls.iter().enumerate().position(|(index, control)| {
            assigned[index].is_none()
                && matches!(control.field("CONTROLTYPE").map(|field| &field.value), Some(F::Int(actual)) if *actual == kind)
        }).ok_or_else(|| crate::EditError::Format(format!(
            "projected panel has no control of type {kind} for {tag}"
        )))?;
        assigned[index] = Some(tag);
    }
    for (index, (control, tag)) in controls.iter_mut().zip(assigned).enumerate() {
        let name = tag.map_or_else(|| format!("KQ_FIXTURE_CONTROL_{index}"), str::to_owned);
        control.add_field(GffField::new("TAG", F::ExoString(name)));
        if roles.is_some() {
            control.add_field(GffField::new("Obj_Parent", F::ExoString(root_tag.into())));
        }
        if tag == Some("LB_GAMES") {
            let Some(F::Struct(item)) =
                control.field_mut("PROTOITEM").map(|field| &mut field.value)
            else {
                return Err(crate::EditError::Format(
                    "projected save list has no prototype item".into(),
                ));
            };
            item.add_field(GffField::new(
                "TAG",
                F::ExoString("FIXTURE_LIST_ITEM".into()),
            ));
        }
    }
    Ok(())
}

pub(super) fn placeholder_panel() -> Result<Vec<u8>> {
    let mut file = GffFile::new_file("GUI ", "placeholder.gui");
    file.root = control(2, "KQ_FIXTURE_PLACEHOLDER", [0, 0, 800, 600]);
    file.root.type_id = u32::MAX;
    file.root
        .add_field(GffField::new("CONTROLS", F::List(Vec::new())));
    Ok(file.to_bytes()?)
}

// Control interface used when reone opens the K2 main menu and binds save/load.
pub(super) const SAVE_LOAD: &[(&str, i32)] = &[
    ("BTN_BACK", 6),
    ("BTN_DELETE", 6),
    ("BTN_SAVELOAD", 6),
    ("LBL_AREANAME", 4),
    ("LBL_PANELNAME", 4),
    ("LBL_PLANETNAME", 4),
    ("LBL_SCREENSHOT", 4),
    ("LB_GAMES", 11),
];

pub(super) const LOADING_SCREEN: &[(&str, i32)] = &[
    ("LBL_HINT", 4),
    ("LBL_LOADING", 4),
    ("LBL_LOGO", 4),
    ("PB_PROGRESS", 10),
];

// Named public control contracts read by reone's HUD. The layout and widget
// records above were authored numerically for this scene.
pub(super) const HUD: &[(&str, i32)] = &[
    ("BTN_ABI", 6),
    ("BTN_CHAR", 6),
    ("BTN_CHAR1", 6),
    ("BTN_CHAR2", 6),
    ("BTN_CHAR3", 6),
    ("BTN_CLEARALL", 6),
    ("BTN_CLEARONE", 6),
    ("BTN_CLEARONE2", 6),
    ("BTN_EQU", 6),
    ("BTN_INV", 6),
    ("BTN_JOU", 6),
    ("BTN_MAP", 6),
    ("BTN_MINIMAP", 6),
    ("BTN_MSG", 6),
    ("BTN_OPT", 6),
    ("BTN_SWAPWEAPONS", 7),
    ("BTN_TARGET0", 6),
    ("BTN_TARGET1", 6),
    ("BTN_TARGET2", 6),
    ("BTN_TARGETDOWN0", 6),
    ("BTN_TARGETDOWN1", 6),
    ("BTN_TARGETDOWN2", 6),
    ("BTN_TARGETUP0", 6),
    ("BTN_TARGETUP1", 6),
    ("BTN_TARGETUP2", 6),
    ("LBL_ARROW", 4),
    ("LBL_ARROW_MARGIN", 4),
    ("LBL_BACK1", 4),
    ("LBL_BACK2", 4),
    ("LBL_BACK3", 4),
    ("LBL_CASH", 4),
    ("LBL_CHAR1", 4),
    ("LBL_CHAR2", 4),
    ("LBL_CHAR3", 4),
    ("LBL_CMBTEFCTINC1", 4),
    ("LBL_CMBTEFCTINC2", 4),
    ("LBL_CMBTEFCTINC3", 4),
    ("LBL_CMBTEFCTRED1", 4),
    ("LBL_CMBTEFCTRED2", 4),
    ("LBL_CMBTEFCTRED3", 4),
    ("LBL_CMBTMODEMSG", 4),
    ("LBL_CMBTMSGBG", 4),
    ("LBL_COMBATBG1", 4),
    ("LBL_COMBATBG2", 4),
    ("LBL_COMBATBG3", 4),
    ("LBL_DARKSHIFT", 4),
    ("LBL_DEBILATATED1", 4),
    ("LBL_DEBILATATED2", 4),
    ("LBL_DEBILATATED3", 4),
    ("LBL_DISABLE1", 4),
    ("LBL_DISABLE2", 4),
    ("LBL_DISABLE3", 4),
    ("LBL_HEALTHBG", 4),
    ("LBL_ITEMLOST", 4),
    ("LBL_ITEMRCVD", 4),
    ("LBL_JOURNAL", 4),
    ("LBL_LEVELUP1", 4),
    ("LBL_LEVELUP2", 4),
    ("LBL_LEVELUP3", 4),
    ("LBL_LIGHTSHIFT", 4),
    ("LBL_LVLUPBG1", 4),
    ("LBL_LVLUPBG2", 4),
    ("LBL_LVLUPBG3", 4),
    ("LBL_MAP", 4),
    ("LBL_MAPBORDER", 4),
    ("LBL_MAPVIEW", 4),
    ("LBL_MENUBG", 4),
    ("LBL_MOULDING1", 4),
    ("LBL_MOULDING2", 4),
    ("LBL_MOULDING3", 4),
    ("LBL_NAME", 4),
    ("LBL_NAMEBG", 4),
    ("LBL_PLOTXP", 4),
    ("LBL_QUEUE0", 4),
    ("LBL_QUEUE1", 4),
    ("LBL_QUEUE2", 4),
    ("LBL_QUEUE3", 4),
    ("LBL_STEALTHXP", 4),
    ("LBL_TARGET0", 6),
    ("LBL_TARGET1", 6),
    ("LBL_TARGET2", 6),
    ("PB_FORCE1", 10),
    ("PB_FORCE2", 10),
    ("PB_FORCE3", 10),
    ("PB_HEALTH", 10),
    ("PB_VIT1", 10),
    ("PB_VIT2", 10),
    ("PB_VIT3", 10),
    ("TB_PAUSE", 7),
    ("TB_SOLO", 7),
    ("TB_STEALTH", 7),
    ("LBL_ACTIONDESC", 4),
    ("LBL_ACTIONDESCBG", 4),
    ("BTN_ACTIONUP5", 6),
    ("BTN_ACTIONDOWN5", 6),
];
