//! `kq mcp` — a Model Context Protocol server over stdio and Streamable HTTP.
//!
//! Each tool is one `kq` subcommand. A call re-runs this same binary as a
//! child process with the matching argv, so the MCP surface can never drift
//! from the CLI: same flags, same JSON, same exit codes, same on-disk index
//! cache.
//!
//! Write tools are enabled on stdio by default unless `--read-only` is passed,
//! and disabled on `--http` / `--tunnel` unless `--allow-writes` is passed.
//!
//! The transport is newline-delimited JSON-RPC 2.0 on stdin/stdout, as the
//! MCP stdio transport specifies. Diagnostics go to stderr only; stdout
//! carries protocol messages and nothing else.
//!
//! The server is synchronous and hand-written instead of built on an SDK:
//! the official Rust SDK needs a newer toolchain than this workspace's MSRV,
//! and a stdio server that only exposes tools is a small, fixed protocol.

use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::{json, Map, Value};

use crate::exit;

/// Protocol revisions this server speaks, newest first. The server answers
/// `initialize` with the client's version when it is listed here, and with
/// the newest one otherwise, as the lifecycle section of the spec requires.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Upper bound on the text returned from one tool call. Large enough for a
/// decoded creature or dialogue, small enough not to flood a context window.
/// Callers narrow with `limit`, `type`, `module`, or a more specific name.
const MAX_OUTPUT_BYTES: usize = 200_000;

/// A full-install `grep` or `graph` on a cold cache can take a while; a hung
/// child must still not wedge the session.
const CALL_TIMEOUT: Duration = Duration::from_secs(300);

/// JSON-RPC error codes.
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

#[derive(clap::Args)]
pub struct Args {
    /// Serve MCP over Streamable HTTP at http://<ADDR>/mcp instead of stdio.
    #[arg(long, value_name = "ADDR", num_args = 0..=1, default_missing_value = "127.0.0.1:8765")]
    pub http: Option<String>,

    /// Expose a local Streamable HTTP bridge over a temporary HTTPS Cloudflare
    /// Quick Tunnel (`cloudflared`) for ChatGPT Web and Claude.ai Web. Implies --http.
    #[arg(long)]
    pub tunnel: bool,

    /// Optional Bearer token required in `Authorization: Bearer <SECRET>` on /mcp.
    #[arg(long, env = "KQ_MCP_TOKEN", value_name = "SECRET")]
    pub token: Option<String>,

    /// Expose read-only tools only (hides write tools on stdio).
    #[arg(long, conflicts_with = "allow_writes")]
    pub read_only: bool,

    /// Expose write tools over `--http` / `--tunnel` (HTTP defaults to read-only).
    #[arg(long, conflicts_with = "read_only")]
    pub allow_writes: bool,
}

/// Server-wide defaults taken from the `kq mcp` invocation's global flags.
#[derive(Clone, Debug)]
pub struct Defaults {
    pub install: Option<PathBuf>,
    pub nwscript: Option<PathBuf>,
    pub no_cache: bool,
    pub writes: bool,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            install: None,
            nwscript: None,
            no_cache: false,
            writes: true,
        }
    }
}

pub fn run(mut defaults: Defaults, args: Args) -> Result<i32> {
    let is_http = args.tunnel || args.http.is_some();
    defaults.writes = if is_http {
        args.allow_writes && !args.read_only
    } else {
        !args.read_only
    };

    if is_http {
        let addr = args.http.unwrap_or_else(|| "127.0.0.1:8765".to_string());
        return crate::mcp_http::run(defaults, addr, args.tunnel, args.token);
    }
    let exe = std::env::current_exe()?;
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = handle_line(&line, &defaults, &|argv| run_kq(&exe, argv)) {
            serde_json::to_writer(&mut out, &reply)?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
    }
    Ok(exit::OK)
}

/// Outcome of one child `kq` run.
#[derive(Debug, Clone)]
pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Handle one inbound line. Returns the response to write, or `None` for a
/// notification (which never gets a reply).
pub fn handle_line(
    line: &str,
    defaults: &Defaults,
    exec: &dyn Fn(&[String]) -> Result<Run>,
) -> Option<Value> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return Some(error(
                Value::Null,
                PARSE_ERROR,
                &format!("parse error: {e}"),
            ))
        }
    };
    let Some(obj) = msg.as_object() else {
        return Some(error(
            Value::Null,
            INVALID_REQUEST,
            "expected a JSON-RPC object",
        ));
    };
    let method = obj.get("method").and_then(Value::as_str);
    let id = obj.get("id").cloned();

    let (Some(method), Some(id)) = (method, id) else {
        // A notification (no id), or a response to a request we never send.
        return None;
    };
    let params = obj.get("params").cloned().unwrap_or(Value::Null);

    Some(match method {
        "initialize" => success(id, initialize(&params)),
        "ping" => success(id, json!({})),
        "tools/list" => success(
            id,
            json!({ "tools": tool_definitions_for(defaults.writes) }),
        ),
        "tools/call" => match call_tool(&params, defaults, exec) {
            Ok(result) => success(id, result),
            Err(message) => error(id, INVALID_PARAMS, &message),
        },
        other => error(id, METHOD_NOT_FOUND, &format!("method not found: {other}")),
    })
}

fn initialize(params: &Value) -> Value {
    let requested = params.get("protocolVersion").and_then(Value::as_str);
    let version = requested
        .filter(|v| PROTOCOL_VERSIONS.contains(v))
        .unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": "kq",
            "title": "kq — KotOR install query and edit",
            "version": env!("CARGO_PKG_VERSION"),
        },
        "instructions": INSTRUCTIONS,
    })
}

const INSTRUCTIONS: &str = "Build and edit Knights of the Old Republic (KotOR / TSL) modules. \
Use kq_info with an explicit install to confirm the game and find module roots. Keep that install \
on subsequent calls when working across projects. Inspect a module with kq_ls and kq_layout_check. \
The GIT is the area's placed-object list. Use kq_cat or kq_get to inspect it, and kq_which to find \
which copy the game loads. Use kq_waypoint_add for a native waypoint and kq_import for resources. \
Preview writes with dry_run=true, review the diff, then apply to the intended destination. \
Install writes default to Override with automatic backups and report whether the result is \
effective or shadowed. Use kq_which or kq_get to verify the persisted result. Playtest the saved \
module with the game or a compatible external engine.";

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub(crate) fn make_error(id: Value, code: i64, message: &str) -> Value {
    error(id, code, message)
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

// ---------------------------------------------------------------------------
// Tools
// ---------------------------------------------------------------------------

/// A source-kind filter shared by `ls`, `grep`, and `graph`.
const SOURCE_KINDS: &[&str] = &[
    "override",
    "module-mod",
    "module-rim",
    "lips",
    "texturepack",
    "rims",
    "stream",
    "chitin",
    "talktable",
];

// Only read-only options are exposed. Pull the help and allowed values from
// the CLI so both transports describe the same algorithms and output modes.
fn delta_properties() -> Value {
    use crate::cmd::delta::lines::Options;
    use clap::{ArgAction, Args};
    let mut props = json!({
        "left": { "type": "string", "description": "Left side: ResRef or resource file." },
        "right": { "type": "string", "description": "Right side. Omit with shadow." },
        "from": { "type": "string", "description": "Container label for the left copy." },
        "against": { "type": "string", "description": "Container label for the right copy." },
        "shadow": { "type": "boolean", "description": "Compare the loaded copy to the next overshadowed copy." },
        "other": { "type": "string", "description": "Look up right (or the same ResRef) in this other install." },
        "envelope": { "type": "boolean", "description": "Include the indexed resource envelopes." },
        "context": { "type": "integer", "minimum": 0, "maximum": 65535, "description": "Unified context lines." }
    });
    let options = Options::augment_args(clap::Command::new("delta"));
    for arg in options.get_arguments() {
        let key = arg.get_id().as_str();
        // Context and format cover these aliases. Terminal escape sequences and
        // NUL-delimited records are not useful in JSON-RPC.
        if matches!(
            key,
            "unified"
                | "context_lines"
                | "stat"
                | "numstat"
                | "shortstat"
                | "name_only"
                | "name_status"
                | "null"
                | "color_moved"
                | "color_moved_ws"
                | "color_words"
                | "ws_error_highlight"
        ) {
            continue;
        }
        let mut prop = match arg.get_action() {
            ArgAction::SetTrue => json!({"type":"boolean"}),
            ArgAction::Append => json!({"type":"array","items":{"type":"string"}}),
            _ if key == "inter_hunk_context" => {
                json!({"type":"integer","minimum":0,"maximum":65535})
            }
            _ if key == "rename_limit" => {
                json!({"type":"integer","minimum":0,"maximum":4294967295u64})
            }
            _ if key == "abbrev" => json!({"type":"integer","minimum":0,"maximum":255}),
            _ => json!({"type":"string"}),
        };
        let mut choices: Vec<_> = arg
            .get_possible_values()
            .iter()
            .map(|v| v.get_name().to_owned())
            .collect();
        if key == "format" {
            choices.push("udiff".into());
        }
        if !choices.is_empty() {
            prop["enum"] = json!(choices);
        }
        if let Some(help) = arg.get_help() {
            prop["description"] = json!(help.to_string());
        }
        props[key] = prop;
    }
    props
}

fn inventory_properties(mut props: Value) -> Value {
    props["diff_filter"] = json!({"type":"string","description":"A, D, M for added, deleted, modified. Use lowercase to exclude."});
    props["reverse"] = json!({"type":"boolean","description":"Reverse the inventories."});
    props["quiet"] = json!({"type":"boolean","description":"Return only a difference indicator."});
    props["format"] =
        json!({"type":"string","enum":["stat","shortstat","name-only","name-status"]});
    props
}

fn inventory_flags(argv: &mut Vec<String>, a: &ToolArgs) -> Result<(), String> {
    if let Some(filter) = a.str("diff_filter")? {
        argv.push(format!("--diff-filter={filter}"));
    }
    for key in ["reverse", "quiet"] {
        if a.bool(key)? {
            argv.push(format!("--{key}"));
        }
    }
    if let Some(mode) = a.str("format")? {
        if !matches!(mode, "stat" | "shortstat" | "name-only" | "name-status") {
            return Err("invalid inventory report format".into());
        }
        argv.push(format!("--{mode}"));
    }
    Ok(())
}

fn install_prop() -> Value {
    json!({
        "type": "string",
        "description": "Game folder, capsule (.mod/.rim/.erf), or loose file to query. \
    Defaults to the server's configured install."
    })
}

fn types_prop() -> Value {
    json!({
        "type": "array",
        "items": { "type": "string" },
        "description": "Only these resource types, e.g. [\"utc\", \"dlg\", \"2da\"]."
    })
}

fn modules_prop() -> Value {
    json!({
        "type": "array",
        "items": { "type": "string" },
        "description": "Only resources from these module roots, e.g. [\"danm13\"]."
    })
}

fn source_prop() -> Value {
    json!({ "type": "string", "enum": SOURCE_KINDS, "description": "Only this source kind." })
}

fn limit_prop(default: u64, what: &str) -> Value {
    json!({
        "type": "integer",
        "minimum": 0,
        "default": default,
        "description": format!("Stop after this many {what}. 0 means no limit.")
    })
}

/// Whether an MCP tool only reads or mutates files on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Read,
    Write,
}

const WRITE_SUFFIX: &str = " Writes into the install (Override by default) with an automatic backup; pass dry_run first to preview.";

fn tool(
    name: &str,
    title: &str,
    kind: ToolKind,
    description: &str,
    props: Value,
    required: &[&str],
) -> Value {
    let mut properties = props.as_object().cloned().unwrap_or_default();
    if !matches!(
        name,
        "kq_init_game"
            | "kq_kit_build"
            | "kq_generate_patch"
            | "kq_key_pack"
            | "kq_layout_build"
            | "kq_area_build"
            | "kq_module_build"
            | "kq_path_build"
            | "kq_model_build"
            | "kq_walkmesh_build"
            | "kq_save_metadata"
            | "kq_save_rename"
            | "kq_save_globals"
            | "kq_save_set_global"
            | "kq_save_party"
            | "kq_save_set_party"
            | "kq_save_inventory"
            | "kq_save_set_inventory"
            | "kq_save_journal"
            | "kq_save_set_journal_state"
    ) {
        properties.insert("install".into(), install_prop());
    }
    let (read_only_hint, destructive_hint, idempotent_hint) = match kind {
        ToolKind::Read => (true, false, true),
        ToolKind::Write => (false, true, false),
    };
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        },
        "annotations": {
            "title": title,
            "readOnlyHint": read_only_hint,
            "destructiveHint": destructive_hint,
            "idempotentHint": idempotent_hint,
            "openWorldHint": false,
        },
    })
}

pub fn tool_definitions() -> Vec<Value> {
    tool_definitions_for(true)
}

pub fn tool_definitions_for(allow_writes: bool) -> Vec<Value> {
    let mut tools = all_tool_definitions();
    if !allow_writes {
        tools.retain(|t| t["annotations"]["readOnlyHint"] == true);
    }
    tools
}

pub fn is_write_tool(name: &str) -> bool {
    all_tool_definitions()
        .iter()
        .find(|t| t["name"] == name)
        .is_some_and(|t| t["annotations"]["readOnlyHint"] == false)
}

fn write_props(with_from: bool) -> Map<String, Value> {
    let mut m = Map::new();
    if with_from {
        m.insert(
            "from".into(),
            json!({ "type": "string", "description": "Read the starting copy from this container label." }),
        );
    }
    m.insert(
        "to".into(),
        json!({ "type": "string", "description": "Install destination: `override` (default) or `module:<name>`." }),
    );
    m.insert(
        "output".into(),
        json!({ "type": "string", "description": "Write encoded bytes to this file path instead of the install." }),
    );
    m.insert(
        "in_place".into(),
        json!({ "type": "boolean", "description": "Overwrite a file target directly instead of passing `output`." }),
    );
    m.insert(
        "dry_run".into(),
        json!({ "type": "boolean", "description": "Preview changes as a `kq-delta-1` diff without writing anything." }),
    );
    m.insert(
        "no_backup".into(),
        json!({ "type": "boolean", "description": "Skip backing up an overwritten file." }),
    );
    m
}

fn all_tool_definitions() -> Vec<Value> {
    let set_desc = format!(
        "Update a GFF field, 2DA cell, TLK field, or SSF slot. Use `--type` (`type`) to create a missing GFF field.{WRITE_SUFFIX}"
    );
    let unset_desc = format!(
        "Delete a GFF field/list item, reset a 2DA cell to ****, clear an SSF slot, or remove an archive member.{WRITE_SUFFIX}"
    );
    let add_desc = format!(
        "Append a GFF list struct (typed JSON), 2DA row, TLK entry, or archive member.{WRITE_SUFFIX}"
    );
    let new_desc = format!(
        "Create a new blank GFF, 2DA, TLK, SSF, or archive resource, or clone an existing template.{WRITE_SUFFIX}"
    );
    let import_desc = format!(
        "Encode `kq-typed-1` JSON, 2DA CSV, or native bytes into native KotOR format and write to disk or install.{WRITE_SUFFIX}"
    );
    let pack_desc = format!(
        "Pack a directory of resource files into a `.mod`, `.erf`, `.rim`, or `.sav` archive.{WRITE_SUFFIX}"
    );
    let unpack_desc = format!(
        "Extract resources from a KEY/BIF index or archive (`.mod`, `.erf`, `.rim`, `.sav`, `.bif`) into a directory.{WRITE_SUFFIX}"
    );
    let rm_desc = format!(
        "Remove a resource from `override` or from a writable container archive.{WRITE_SUFFIX}"
    );

    let dialogue_links = json!({"type":"array","items":{"type":"object","properties":{
        "target":{"type":"string"},"condition":{"type":"string"},"condition2":{"type":"string"},
        "is_child":{"type":"boolean"}
    },"required":["target"],"additionalProperties":false}});
    let dialogue_replies = json!({"type":"array","items":{"type":"object","properties":{
        "id":{"type":"string"},
        "text":{"oneOf":[{"type":"string"},{"type":"object","properties":{
            "strref":{"type":"integer","minimum":0,"maximum":u32::MAX},
            "english":{"type":"string"}
        },"required":["strref"],"additionalProperties":false}]},
        "links": dialogue_links, "speaker":{"type":"string"},"listener":{"type":"string"},
        "script":{"type":"string"},"script2":{"type":"string"},"sound":{"type":"string"},
        "voice":{"type":"string"},"delay":{"type":"integer","minimum":0,"maximum":u32::MAX}
    },"required":["id","text"],"additionalProperties":false}});
    let mut dialogue_entries = dialogue_replies.clone();
    dialogue_entries["items"]["properties"]["static_camera_id"] = json!({
        "type":"integer","minimum":1,"maximum":i32::MAX,
        "description":"ID of a static camera placed in the area's GIT."
    });
    let mut dialogue_build = write_props(false);
    dialogue_build.insert(
        "blueprint".into(),
        json!({"type":"object","properties":{
        "resref":{"type":"string"},"starts":dialogue_links,"entries":dialogue_entries,
        "replies":dialogue_replies,"end_script":{"type":"string"},"abort_script":{"type":"string"}
    },"required":["resref","starts","entries"],"additionalProperties":false}),
    );
    let mut dialogue_write = write_props(true);
    dialogue_write.insert(
        "target".into(),
        json!({ "type": "string", "description": "DLG resource name or file path." }),
    );
    let mut dialogue_apply = dialogue_write.clone();
    dialogue_apply.insert(
        "story".into(),
        json!({ "type": "string", "description": "Path to edited JSON from kq_dialogue_twine_export." }),
    );
    let mut dialogue_import = write_props(false);
    dialogue_import.insert(
        "story".into(),
        json!({ "type": "string", "description": "Path to the Twine JSON story." }),
    );
    dialogue_import.insert(
        "resref".into(),
        json!({ "type": "string", "description": "ResRef for the new DLG, without the extension." }),
    );
    let mut journal_end = write_props(true);
    journal_end.insert(
        "target".into(),
        json!({"type":"string","description":"JRL resource name or file path."}),
    );
    journal_end.insert(
        "quest".into(),
        json!({"type":"string","description":"Existing quest tag."}),
    );
    journal_end.insert("entry".into(), json!({"type":"integer","minimum":0,"maximum":u32::MAX,"description":"Existing entry state ID."}));
    journal_end.insert(
        "state".into(),
        json!({"type":"string","enum":["active","completed"]}),
    );
    let scene_kinds = json!([
        "creature",
        "door",
        "placeable",
        "waypoint",
        "trigger",
        "sound",
        "store",
        "encounter",
        "camera"
    ]);
    let mut scene_transform = write_props(true);
    scene_transform.insert(
        "target".into(),
        json!({"type":"string","description":"Area GIT resource name, binary file, or kq-typed-1 JSON."}),
    );
    scene_transform.insert(
        "kind".into(),
        json!({"type":"string","enum":scene_kinds,"description":"Entity category to modify."}),
    );
    scene_transform.insert(
        "index".into(),
        json!({"type":"integer","minimum":0,"maximum":u32::MAX,"description":"Zero-based index within that entity list."}),
    );
    scene_transform.insert(
        "position".into(),
        json!({"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"Absolute XYZ coordinates."}),
    );
    scene_transform.insert(
        "translate".into(),
        json!({"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"Relative XYZ offset."}),
    );
    scene_transform.insert(
        "bearing".into(),
        json!({"type":"number","description":"Facing angle in radians (door, placeable, creature, waypoint, store)."}),
    );
    scene_transform.insert(
        "orientation".into(),
        json!({"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4,"description":"Quaternion XYZW orientation (camera only)."}),
    );
    let mut scene_remove = write_props(true);
    scene_remove.insert(
        "target".into(),
        json!({"type":"string","description":"Area GIT resource name, binary file, or kq-typed-1 JSON."}),
    );
    scene_remove.insert(
        "kind".into(),
        json!({"type":"string","enum":scene_kinds,"description":"Entity category to remove from."}),
    );
    scene_remove.insert(
        "index".into(),
        json!({"type":"integer","minimum":0,"maximum":u32::MAX,"description":"Zero-based index within that entity list."}),
    );
    let mut dialogue_redirect = dialogue_write;
    dialogue_redirect.insert(
        "link".into(),
        json!({ "type": "string", "description": "Link path, such as StartingList[0]." }),
    );
    dialogue_redirect.insert("index".into(), json!({ "type": "integer", "minimum": 0, "maximum": u32::MAX, "description": "Zero-based destination node index." }));

    let mut set_p = write_props(true);
    set_p.insert(
        "target".into(),
        json!({ "type": "string", "description": "ResRef, file path, or `kq-typed-1` JSON." }),
    );
    set_p.insert("path".into(), json!({ "type": "string", "description": "Field/cell/entry path (`A.B[3].C`, `row.col`, `@label.col`, `0.text`, `Battlecry 1`)." }));
    set_p.insert(
        "value".into(),
        json!({ "type": "string", "description": "Value to assign." }),
    );
    set_p.insert("type".into(), json!({ "type": "string", "description": "Explicit GFF field type when creating a missing field (Byte, Short, Int, Float, ExoString, ResRef, ...)." }));

    let mut faction_write = write_props(false);
    faction_write.remove("to");
    faction_write.insert(
        "target".into(),
        json!({"type":"string","description":"Save folder, SAVEGAME.sav, or loose FAC."}),
    );
    faction_write.insert(
        "observer".into(),
        json!({"type":"string","description":"The observing faction ID or name."}),
    );
    faction_write.insert(
        "subject".into(),
        json!({"type":"string","description":"The observed faction ID or name."}),
    );
    faction_write.insert(
        "value".into(),
        json!({"type":"integer","minimum":0,"maximum":100}),
    );
    let mut area_lighting_p = write_props(true);
    let channel = json!({"type":"integer","minimum":0,"maximum":255});
    let rgb = json!({"type":"array","minItems":3,"maxItems":3,"items":channel});
    area_lighting_p.insert(
        "target".into(),
        json!({"type":"string","description":"Area ARE path or ResRef."}),
    );
    area_lighting_p.insert(
        "lighting".into(),
        json!({
            "type":"object","minProperties":1,"additionalProperties":false,"properties":{
                "sun_ambient":rgb, "sun_diffuse":rgb, "dynamic_ambient":rgb,
                "sun_shadows":{"type":"boolean"}, "shadow_opacity":channel,
                "sun_fog":{"type":"object","additionalProperties":false,
                    "required":["enabled","near","far","color"],
                    "properties":{"enabled":{"type":"boolean"},"near":{"type":"number","minimum":0},
                                 "far":{"type":"number","minimum":0},"color":rgb}}
            }
        }),
    );
    let mut area_audio_p = write_props(true);
    let native_int = json!({"type":"integer","minimum":i32::MIN,"maximum":i32::MAX});
    area_audio_p.insert(
        "target".into(),
        json!({"type":"string","description":"Area GIT path or ResRef."}),
    );
    area_audio_p.insert(
        "audio".into(),
        json!({
            "type":"object","minProperties":1,"additionalProperties":false,"properties":{
                "ambient_day":native_int, "ambient_day_volume":native_int,
                "ambient_night":native_int, "ambient_night_volume":native_int,
                "environment":native_int, "music_day":native_int, "music_night":native_int,
                "music_battle":native_int, "music_delay":native_int
            }
        }),
    );
    let mut area_map_p = write_props(true);
    area_map_p.insert(
        "target".into(),
        json!({"type":"string","description":"Area ARE path or ResRef."}),
    );
    let point_pair = |kind: &str| {
        json!({"type":"array","minItems":2,"maxItems":2,
        "items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":kind}}})
    };
    area_map_p.insert("calibration".into(), json!({
        "type":"object","properties":{
            "north_axis":{"enum":["positive_y","negative_y","positive_x","negative_x"]},
            "resolution_x":{"type":"integer","minimum":0,"maximum":i32::MAX},
            "zoom":{"type":"integer","minimum":1,"maximum":i32::MAX},
            "world_points":point_pair("number"),
            "map_points":{"oneOf":[
                {"type":"object","properties":{"units":{"const":"normalized"},"game":{"enum":["k1","k2"]},"points":point_pair("number")},"required":["units","game","points"],"additionalProperties":false},
                {"type":"object","properties":{"units":{"const":"pixels"},"points":point_pair("integer")},"required":["units","points"],"additionalProperties":false}
            ]}
        },
        "required":["north_axis","resolution_x","zoom","world_points","map_points"],
        "additionalProperties":false
    }));
    let mut waypoint_build_p = write_props(false);
    let localized = json!({"anyOf":[{"type":"string"},{"type":"object","properties":{"strref":{"type":"integer","minimum":0,"maximum":u32::MAX}},"required":["strref"],"additionalProperties":false}]});
    waypoint_build_p.insert(
        "blueprint".into(),
        json!({
            "type":"object",
            "properties":{
                "resref":{"type":"string"},"tag":{"type":"string"},
                "name":localized,"map_note":localized,"map_note_enabled":{"type":"boolean"}
            },
            "required":["resref","tag"],
            "additionalProperties":false
        }),
    );
    let mut waypoint_p = write_props(true);
    waypoint_p.insert(
        "target".into(),
        json!({ "type": "string", "description": "Area GIT path or ResRef." }),
    );
    waypoint_p.insert("blueprint".into(), json!({"type":"string","description":"Copy name and map-note fields from this UTW path or indexed resource."}));
    waypoint_p.insert("waypoint".into(), json!({
        "type": "object",
        "properties": {
            "tag": { "type": "string", "description": "Waypoint tag used by scripts." },
            "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "bearing_degrees": { "type": "number", "default": 0 },
            "template": { "type": "string", "description": "Optional UTW template ResRef." },
            "name": { "type": "string", "description": "Optional English display name." },
            "map_note": { "type": "string", "description": "Optional English map note." }
        },
        "required": ["tag", "position"],
        "additionalProperties": false
    }));
    let mut camera_p = write_props(true);
    camera_p.insert(
        "target".into(),
        json!({"type":"string","description":"Area GIT path or ResRef."}),
    );
    camera_p.insert("camera".into(), json!({
        "type":"object",
        "properties":{
            "camera_id":{"type":"integer","minimum":i32::MIN,"maximum":i32::MAX},
            "position":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3},
            "orientation":{"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4,"description":"Native GFF component order (x, y, z, w)."},
            "field_of_view":{"type":"number"},
            "height":{"type":"number"},
            "pitch":{"type":"number"},
            "mic_range":{"type":"number"}
        },
        "required":["camera_id","position","orientation","field_of_view","height","pitch"],
        "additionalProperties":false
    }));
    let mut door_p = write_props(true);
    door_p.insert("target".into(), json!({"type":"string"}));
    door_p.insert(
        "door".into(),
        json!({
            "type":"object",
            "properties":{
                "template":{"type":"string"}, "tag":{"type":"string"},
                "position":{"type":"array", "items":{"type":"number"}, "minItems":3, "maxItems":3},
                "bearing":{"type":"number", "description":"Bearing in radians."},
                "transition":{
                    "type":"object",
                    "properties":{
                        "module":{"type":"string"}, "tag":{"type":"string"},
                        "kind":{"enum":["door","waypoint"]}
                    },
                    "required":["module","tag","kind"], "additionalProperties":false
                }
            },
            "required":["template","tag","position","bearing"], "additionalProperties":false
        }),
    );
    let mut placeable_p = write_props(true);
    placeable_p.insert("target".into(), json!({"type":"string"}));
    placeable_p.insert("placeable".into(), json!({"type":"object", "properties":{"template":{"type":"string"}, "position":{"type":"array", "items":{"type":"number"}, "minItems":3, "maxItems":3}, "bearing":{"type":"number", "description":"Bearing in radians."}}, "required":["template","position","bearing"], "additionalProperties":false}));
    let mut trigger_build_p = write_props(false);
    trigger_build_p.insert("blueprint".into(), json!({"type":"object", "properties":{"resref":{"type":"string"},"tag":{"type":"string"},"on_enter":{"type":"string"},"on_exit":{"type":"string"},"transition":{"type":"boolean"}}, "required":["resref","tag"], "anyOf":[{"required":["on_enter"]},{"required":["on_exit"]},{"properties":{"transition":{"const":true}},"required":["transition"]}], "additionalProperties":false}));
    let mut sound_build_p = write_props(false);
    sound_build_p.insert("blueprint".into(), json!({
        "type":"object",
        "properties":{
            "resref":{"type":"string"}, "tag":{"type":"string"},
            "sounds":{"type":"array","minItems":1,"items":{"type":"string"}},
            "volume":{"type":"integer","minimum":0,"maximum":127},
            "priority":{"type":"integer","minimum":0,"maximum":255},
            "active":{"type":"boolean"}, "looping":{"type":"boolean"},
            "continuous":{"type":"boolean"}, "random":{"type":"boolean"},
            "interval_ms":{"type":"integer","minimum":0,"maximum":4294967295u64},
            "distance":{"type":"object","properties":{"min":{"type":"number"},"max":{"type":"number"}},
                        "required":["min","max"],"additionalProperties":false}
        },
        "required":["resref","tag","sounds","volume","priority"],"additionalProperties":false
    }));
    let mut sound_add_p = write_props(true);
    sound_add_p.insert("target".into(), json!({"type":"string"}));
    sound_add_p.insert(
        "sound".into(),
        json!({
            "type":"object","properties":{
                "template":{"type":"string"},
                "position":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3}
            },
            "required":["template","position"],"additionalProperties":false
        }),
    );
    let mut door_build_p = write_props(false);
    door_build_p.insert(
        "blueprint".into(),
        json!({
            "type":"object",
            "properties":{
                "resref":{"type":"string"}, "tag":{"type":"string"}, "name":{"type":"string"},
                "generic_type":{"type":"integer", "minimum":0, "maximum":255},
                "lock_dc":{"type":"integer", "minimum":0, "maximum":255},
                "on_open":{"type":"string"}
            },
            "required":["resref","tag","name","generic_type"],
            "additionalProperties":false
        }),
    );
    let mut encounter_build_p = write_props(false);
    encounter_build_p.insert(
        "blueprint".into(),
        json!({
            "type":"object",
            "properties":{
                "resref":{"type":"string"},"tag":{"type":"string"},
                "faction":{"type":"integer","minimum":0,"maximum":u32::MAX},
                "difficulty_index":{"type":"integer","minimum":i32::MIN,"maximum":i32::MAX},
                "recommended_creatures":{"type":"integer","minimum":1,"maximum":i32::MAX},
                "max_creatures":{"type":"integer","minimum":1,"maximum":i32::MAX},
                "active":{"type":"boolean"},"player_only":{"type":"boolean"},
                "creatures":{"type":"array","minItems":1,"items":{
                    "type":"object",
                    "properties":{
                        "template":{"type":"string"},
                        "appearance":{"type":"integer","minimum":i32::MIN,"maximum":i32::MAX},
                        "challenge_rating":{"type":"number","minimum":0},
                        "single_spawn":{"type":"boolean"},
                        "guaranteed_count":{"type":"integer","minimum":0,"maximum":i32::MAX,"description":"KotOR II only."}
                    },
                    "required":["template","appearance","challenge_rating"],
                    "additionalProperties":false
                }},
                "respawn":{"type":"object","properties":{
                    "delay_seconds":{"type":"integer","minimum":0,"maximum":i32::MAX / 1000},
                    "count":{"type":"integer","anyOf":[{"const":-1},{"minimum":1,"maximum":i32::MAX}]}
                },"required":["delay_seconds","count"],"additionalProperties":false},
                "on_entered":{"type":"string"},"on_exit":{"type":"string"},
                "on_exhausted":{"type":"string"},"on_heartbeat":{"type":"string"},
                "on_user_defined":{"type":"string"}
            },
            "required":["resref","tag","faction","difficulty_index","recommended_creatures","max_creatures","creatures"],
            "additionalProperties":false
        }),
    );
    let xyz = json!({"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3});
    let mut encounter_p = write_props(true);
    encounter_p.insert("target".into(), json!({"type":"string"}));
    encounter_p.insert(
        "encounter".into(),
        json!({
            "type":"object",
            "properties":{
                "template":{"type":"string"},"position":xyz,
                "geometry":{"type":"array","minItems":3,"items":xyz,"description":"Relative XYZ activation vertices."},
                "spawn_points":{"type":"array","items":{
                    "type":"object","properties":{"position":xyz,"orientation":{"type":"number"}},
                    "required":["position","orientation"],"additionalProperties":false
                },"description":"Absolute area coordinates with orientation in radians."}
            },
            "required":["template","position","geometry"],"additionalProperties":false
        }),
    );
    let mut creature_build_p = write_props(false);
    creature_build_p.insert(
        "blueprint".into(),
        json!({
            "type": "object",
            "properties": {
                "resref": {"type":"string"}, "tag": {"type":"string"}, "name": {"type":"string"},
                "appearance": {"type":"integer", "minimum":0,"maximum":u16::MAX},
                "faction": {"type":"integer", "minimum":0,"maximum":u16::MAX},
                "race": {"type":"integer", "minimum":0,"maximum":u8::MAX},
                "gender": {"type":"integer", "minimum":0,"maximum":u8::MAX},
                "class": {"type":"integer", "minimum":0,"maximum":u8::MAX},
                "level": {"type":"integer", "minimum":1,"maximum":i16::MAX},
                "hit_points": {"type":"integer", "minimum":1,"maximum":i16::MAX},
                "conversation": {"type":"string"}
            },
            "required": ["resref","tag","name","appearance","faction","race","gender","class","level","hit_points"],
            "additionalProperties": false
        }),
    );
    let mut creature_p = write_props(true);
    creature_p.insert("target".into(), json!({"type":"string"}));
    creature_p.insert(
        "creature".into(),
        json!({
            "type":"object",
            "properties":{
                "template":{"type":"string"},
                "position":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3},
                "bearing":{"type":"number","description":"Bearing in radians."}
            },
            "required":["template","position","bearing"], "additionalProperties":false
        }),
    );
    let mut store_build_p = write_props(false);
    store_build_p.insert(
        "blueprint".into(),
        json!({
            "type":"object",
            "properties":{
                "resref":{"type":"string"}, "tag":{"type":"string"}, "name":{"type":"string"},
                "mark_up":{"type":"integer","minimum":i32::MIN,"maximum":i32::MAX},
                "mark_down":{"type":"integer","minimum":i32::MIN,"maximum":i32::MAX},
                "can_buy":{"type":"boolean"}, "can_sell":{"type":"boolean"},
                "on_open":{"type":"string"},
                "inventory":{"type":"array","items":{"type":"object","properties":{
                    "item":{"type":"string"},"infinite":{"type":"boolean"}
                },"required":["item"],"additionalProperties":false}}
            },
            "required":["resref","tag","name","mark_up","mark_down","can_buy","can_sell"],
            "additionalProperties":false
        }),
    );
    let mut store_p = write_props(true);
    store_p.insert("target".into(), json!({"type":"string"}));
    store_p.insert(
        "store".into(),
        json!({
            "type":"object",
            "properties":{
                "template":{"type":"string"},
                "position":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3},
                "bearing":{"type":"number","description":"Bearing in radians."}
            },
            "required":["template","position","bearing"], "additionalProperties":false
        }),
    );
    let mut item_build_p = write_props(false);
    item_build_p.insert("blueprint".into(), json!({
        "type": "object",
        "properties": {
            "resref": {"type":"string"}, "tag": {"type":"string"}, "name": {"type":"string"},
            "base_item": {"type":"integer","minimum":0,"maximum":i32::MAX},
            "description": {"type":"string"},
            "stack_size": {"type":"integer","minimum":1,"maximum":u16::MAX},
            "model_variation": {"type":"integer","minimum":0,"maximum":u8::MAX},
            "texture_variation": {"type":"integer","minimum":0,"maximum":u8::MAX},
            "charges": {"type":"integer","minimum":0,"maximum":u8::MAX},
            "additional_cost": {"type":"integer","minimum":0,"maximum":u32::MAX},
            "plot": {"type":"boolean"},
            "properties": {"type":"array","items":{
                "type":"object",
                "properties": {
                    "property_name":{"type":"integer","minimum":0,"maximum":u16::MAX},
                    "subtype":{"type":"integer","minimum":0,"maximum":u16::MAX},
                    "cost_table":{"type":"integer","minimum":0,"maximum":u8::MAX},
                    "cost_value":{"type":"integer","minimum":0,"maximum":u16::MAX},
                    "param1":{"type":"integer","minimum":0,"maximum":u8::MAX},
                    "param1_value":{"type":"integer","minimum":0,"maximum":u8::MAX},
                    "chance_appear":{"type":"integer","minimum":0,"maximum":100},
                    "usable":{"type":"boolean"},
                    "uses_per_day":{"type":"integer","minimum":0,"maximum":u8::MAX},
                    "upgrade_type":{"type":"integer","minimum":0,"maximum":u8::MAX},
                    "prop_upgrade":{"type":"integer","minimum":0,"maximum":u16::MAX}
                },
                "required":["property_name","subtype","cost_table","cost_value","param1","param1_value"],
                "additionalProperties":false
            }}
        },
        "required":["resref","tag","name","base_item"],
        "additionalProperties":false
    }));
    let mut placeable_build_p = write_props(false);
    placeable_build_p.insert("blueprint".into(), json!({"type":"object", "properties":{"resref":{"type":"string"},"tag":{"type":"string"},"name":{"type":"string"},"appearance":{"type":"integer", "minimum":0},"static_object":{"type":"boolean"},"usable":{"type":"boolean"},"on_used":{"type":"string"},"inventory":{"type":"array","items":{"type":"string"}}}, "required":["resref","tag","name","appearance","static_object","usable"], "additionalProperties":false}));
    let mut module_entry_p = write_props(true);
    module_entry_p.insert(
        "target".into(),
        json!({"type": "string", "description": "Module IFO file or indexed resource name."}),
    );
    module_entry_p.insert("from".into(), json!({"type": "string", "description": "Required source module when the target is indexed."}));
    module_entry_p.insert("to".into(), json!({"type": "string", "description": "Explicit module destination, `module:<name>`. For a file destination, pass `output`."}));
    module_entry_p.insert("entry".into(), json!({
        "type": "object",
        "minProperties": 1,
        "additionalProperties": false,
        "properties": {
            "name": {"type": "string", "description": "Localized module name written to language 0."},
            "tag": {"type": "string", "description": "Module tag written to Mod_Tag."},
            "voiceover_id": {"type": "string", "description": "Module voice-over identifier written to Mod_VO_ID."},
            "area": {"type": "string", "description": "Area ResRef declared in the IFO."},
            "position": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
            "facing_degrees": {"type": "number", "description": "Facing in degrees from +X toward +Y."}
        }
    }));
    let mut trigger_p = write_props(true);
    trigger_p.insert(
        "target".into(),
        json!({ "type": "string", "description": "Area GIT path or ResRef." }),
    );
    trigger_p.insert("trigger".into(), json!({
        "type": "object",
        "properties": {
            "tag": { "type": "string", "minLength": 1 },
            "template": { "type": "string", "minLength": 1, "maxLength": 16, "pattern": "^[A-Za-z0-9_]+$", "description": "Existing UTT ResRef; scripts stay in that blueprint." },
            "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "transition": { "type": "object", "properties": {"module":{"type":"string"}, "waypoint":{"type":"string"}}, "required":["module","waypoint"], "additionalProperties":false },
            "geometry": { "type": "array", "minItems": 3, "items": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }, "description": "Polygon XYZ points relative to position, with nonzero XY area." }
        },
        "required": ["tag", "template", "position", "geometry"],
        "additionalProperties": false
    }));
    let mut unset_p = write_props(true);
    unset_p.insert(
        "target".into(),
        json!({ "type": "string", "description": "ResRef or file path." }),
    );
    unset_p.insert(
        "path".into(),
        json!({ "type": "string", "description": "Path to remove or clear." }),
    );

    let mut add_p = write_props(true);
    add_p.insert(
        "target".into(),
        json!({ "type": "string", "description": "ResRef or file path." }),
    );
    add_p.insert("path".into(), json!({ "type": "string", "description": "GFF list path, 2DA `@label`, empty string for TLK, or `member.ext` for archives." }));
    add_p.insert(
        "json".into(),
        json!({ "type": "string", "description": "JSON payload to append." }),
    );

    let mut new_p = write_props(false);
    new_p.remove("in_place");
    new_p.insert("type".into(), json!({ "type": "string", "description": "Resource type extension (utc, uti, dlg, 2da, tlk, ssf, mod, erf)." }));
    new_p.insert(
        "resref".into(),
        json!({ "type": "string", "description": "ResRef stem without extension." }),
    );
    new_p.insert("from".into(), json!({ "type": "string", "description": "Clone an existing resource instead of starting blank." }));
    new_p.insert(
        "file_type".into(),
        json!({ "type": "string", "description": "Explicit 4-char GFF header type tag." }),
    );
    new_p.insert("columns".into(), json!({ "type": "string", "description": "Comma-separated column labels when creating a 2da." }));

    let mut import_p = write_props(false);
    import_p.insert("validate_timeline".into(), json!({ "type": "boolean", "description": "Validate LIP duration and ordered keyframe times before writing (default: false, preserving stock timing)." }));
    import_p.insert("file".into(), json!({ "type": "string", "description": "Input file path (`kq-typed-1` JSON including LIP tracks, `.csv`, or native binary)." }));
    import_p.insert("as".into(), json!({ "type": "string", "description": "Target `<resref>.<ext>` name when importing into install." }));
    import_p.insert("format".into(), json!({ "type": "string", "enum": ["auto", "typed", "csv", "native"], "description": "Input format (default: auto)." }));

    vec![
        tool(
            "kq_module_check",
            "Check a module entry area",
            ToolKind::Read,
            "Check the module IFO and the entry area's ARE and GIT resources. Optionally check every declared area. Pass module for an indexed installation, or install pointing to a standalone module capsule.",
            json!({
                "module": {"type": "string", "description": "Module root in an indexed installation, for example study."},
                "all_areas": {"type": "boolean", "description": "Check the IFO area list and the ARE/GIT pair for each declared area."},
                "links": {"type":"boolean", "description":"Audit linked destination modules and entry-area tags."},
                "blueprints": {"type":"boolean", "description":"Check the native blueprints referenced by area placements."},
                "audio": {"type":"boolean", "description":"Check area music and ambient-sound table rows and audio asset references."},
                "sound_emitters": {"type":"boolean", "description":"Check clips referenced in placed sound emitters and UTS blueprints."},
                "scripts": {"type":"boolean", "description":"Check compiled scripts bound to module, area and placed-object events. With dialogues enabled, also check scripts bound to referenced dialogue."},
                "dialogues": {"type":"boolean", "description":"Check conversation references and link targets for placed creatures, doors and placeables."},
                "dialogue_cameras": {"type":"boolean", "description":"With dialogues enabled, check static camera references against each placement's area GIT."},
                "layout": {"type":"boolean", "description":"Check room placement, visibility references and area walkmesh transitions."},
                "layout_models": {"type":"boolean", "description":"With layout enabled, audit model pairs and direct material dependencies."},
                "layout_compatible": {"type":"boolean", "description":"With layout enabled, recover supported retail layout variants and report source diagnostics."}
            }),
            &[],
        ),
        tool(
            "kq_layout_check",
            "Check room references",
            ToolKind::Read,
            "Check room references from an indexed area or two local files. Pass area (and optionally module), or pass both lyt and vis. Returns counts and up to 100 missing references.",
            json!({
                "compatible": {"type": "boolean", "description": "Recover supported retail layout variants and report source diagnostics."},
                "area": {"type": "string", "description": "Indexed area ResRef, for example atrium"},
                "module": {"type": "string", "description": "Limit indexed lookup to this module"},
                "walkmeshes": {"type": "boolean", "description": "Check indexed walkmesh transitions and report unmatched reverse edges."},
                "models": {"type": "boolean", "description": "Check indexed LYT model pairs and their direct material dependencies."},
                "lyt": {"type": "string", "description": "Local LYT file path"},
                "vis": {"type": "string", "description": "Local VIS file path"}
            }),
            &[],
        ),
        tool(
            "kq_info",
            "Summarize install",
            ToolKind::Read,
            "Summarize a KotOR install, capsule, or folder: detected game, resource counts by \
source (or by type), module count. Start here to confirm the target resolves.",
            json!({
                "by_type": { "type": "boolean", "description": "Count by resource type instead of by source." }
            }),
            &[],
        ),
        tool(
            "kq_ls",
            "List resources",
            ToolKind::Read,
            "List resources by name. A bare pattern is a substring match; `*` and `?` are globs. \
Returns one JSON object per line with name, type, source, container, and module.",
            json!({
                "pattern": { "type": "string", "description": "Name substring or glob." },
                "type": types_prop(),
                "module": modules_prop(),
                "source": source_prop(),
                "loaded": { "type": "boolean", "description": "Only the copy the game loads." },
                "limit": limit_prop(200, "results"),
            }),
            &[],
        ),
        tool(
            "kq_which",
            "Resolve a ResRef",
            ToolKind::Read,
            "Show every copy of a ResRef in load order. The entry marked as loaded is the one \
the game uses; the rest are overshadowed. Use before kq_cat when Override may shadow chitin.",
            json!({
                "resref": { "type": "string", "description": "ResRef, with or without extension, e.g. appearance.2da." },
                "type": { "type": "string", "description": "Resource type when the name is ambiguous." },
            }),
            &["resref"],
        ),
        tool(
            "kq_cat",
            "Read a resource",
            ToolKind::Read,
            "Decode one resource to text: GFF (utc, dlg, git, ...) as a field tree, 2DA as rows, \
TLK entries, NCS as decompiled NSS (or disassembly with `disasm`). Reads the loaded copy unless \
`from` or `module` selects another.",
            json!({
                "resref": { "type": "string", "description": "ResRef to read. Omit only with `tag`." },
                "type": { "type": "string", "description": "Resource type when the name is ambiguous." },
                "format": {
                    "type": "string",
                    "enum": ["json", "gron", "outline", "mdl-ascii", "mdl-ascii-pykotor", "walkmesh-source", "walkmesh-ascii", "obj", "gltf", "glb"],
                    "description": "json (default): decoded envelope. gron: one `path = value` line per leaf, best for quoting fields. outline: indented tree. mdl-ascii: recompilable text for a supported PC tile MDL/MDX pair. mdl-ascii-pykotor: use PyKotor's counted AABB header. walkmesh-source: editable JSON for walkmesh-build. walkmesh-ascii: MDLOps text for an area WOK or placeable PWK. obj: Wavefront OBJ geometry. gltf: self-contained glTF 2.0 JSON. glb: base64-encoded binary GLB v2 container."
                },
                "supermodel": { "type": "string", "description": "Binary MDL parent for exact ASCII export of a linked model." },
                "from": { "type": "string", "description": "Container label from kq_which, or a resource/archive file path." },
                "module": { "type": "string", "description": "Read the highest-precedence copy from this module root." },
                "tag": { "type": "string", "description": "Read a placed GIT object by Tag. Requires `module` and `type`." },
                "disasm": { "type": "boolean", "description": "For NCS: instruction disassembly instead of decompiled NSS." },
            }),
            &[],
        ),
        tool(
            "kq_grep",
            "Search decoded contents",
            ToolKind::Read,
            "Regex search over decoded resource text (GFF fields, 2DA cells, TLK strings, NCS, \
plain text). Each hit carries the resource and the field path that matched.",
            json!({
                "pattern": { "type": "string", "description": "Regex, or a literal with fixed_strings." },
                "name_glob": { "type": "string", "description": "Only resources whose name matches this glob." },
                "type": types_prop(),
                "module": modules_prop(),
                "source": source_prop(),
                "ignore_case": { "type": "boolean", "description": "Case-insensitive match." },
                "fixed_strings": { "type": "boolean", "description": "Treat pattern as a literal." },
                "files_with_matches": { "type": "boolean", "description": "Only list matching resource names." },
                "context": { "type": "integer", "minimum": 0, "description": "Lines of context around each match." },
                "loaded": { "type": "boolean", "description": "Only the copy the game loads." },
                "limit": limit_prop(50, "matching resources"),
            }),
            &["pattern"],
        ),
        tool(
            "kq_graph",
            "Reference graph",
            ToolKind::Read,
            "Report used, unused, and overshadowed resources reachable from the game's live \
reference graph. With `name`, show one ResRef or module: who references it and what it references.",
            json!({
                "name": { "type": "string", "description": "ResRef or module root to zoom into." },
                "type": types_prop(),
                "module": modules_prop(),
                "source": source_prop(),
                "format": {
                    "type": "string",
                    "enum": ["summary", "lists", "tree"],
                    "description": "summary: counts. lists: used/unused/overshadowed paths. tree: reachability tree."
                },
                "no_assets": { "type": "boolean", "description": "Exclude textures, models, and audio." },
                "depth": { "type": "integer", "minimum": 0, "description": "Tree depth for format=tree. 0 is unlimited." },
                "missing": { "type": "boolean", "description": "With `name`: include referenced ResRefs that do not exist." },
                "limit": limit_prop(200, "rows"),
            }),
            &[],
        ),
        tool(
            "kq_delta",
            "Compare two resources",
            ToolKind::Read,
            "Structured diff of two decoded resources. Compare two ResRefs or files, two copies \
of one ResRef (`from`/`against`), the loaded copy against what it shadows (`shadow`), or the \
same ResRef across installs (`other`). For two NCS inputs, also check complete byte \
equality and report SHA-256 hashes and first differing offsets under `ncs`. Use `format` for line-oriented output. Advanced Git filters and no_index (filesystem trees) require Git on PATH.",
            delta_properties(),
            &["left"],
        ),
        tool(
            "kq_install_layout",
            "Export indexed installation layout",
            ToolKind::Write,
            "Write a JSON layout usable by init-game. Captures physical archive member names, optional unindexed file paths, optional BIF 2DA labels, room inventories, and the master talk table entry count. Resource payloads and table cells are excluded; pass dry_run first to preview.",
            json!({
                "output": {"type": "string", "description": "Destination layout JSON file."},
                "table_shapes": {"type": "boolean", "description": "Include BIF 2DA column names and row labels."},
                "camera_model_shapes": {"type": "boolean", "description": "Include clip names from standalone Override camera MDLs."},
                "room_shapes": {"type": "boolean", "description": "Include archived and loose Override LYT/VIS names and archived ARE room order."},
                "talk_table_shape": {"type": "boolean", "description": "Include the master talk table entry count without exporting strings."},
                "all_files": {"type": "boolean", "description": "Include unindexed regular file paths from the installation."},
                "audio_shapes": {"type": "boolean", "description": "Identify loose MP3 paths that use a RIFF/WAVE container."},
                "dry_run": {"type": "boolean"},
                "no_backup": {"type": "boolean"}
            }),
            &["output"],
        ),
        tool(
            "kq_install_diff",
            "Compare two KotOR installations",
            ToolKind::Read,
            "List changed indexed resource copies across two installations, including copies inside archives.",
            inventory_properties(json!({
                "other": { "type": "string", "description": "Path to the second installation." },
                "pattern": { "type": "string", "description": "Optional ResRef pattern." },
                "type": types_prop(),
                "module": modules_prop(),
                "source": source_prop(),
            })),
            &["other"],
        ),
        tool(
            "kq_module_diff",
            "Compare two module archives",
            ToolKind::Read,
            "List added, removed, and modified resource payloads in two named module archives.",
            inventory_properties(json!({
                "left": { "type": "string", "description": "Left archive filename." },
                "right": { "type": "string", "description": "Right archive filename. Defaults to left with other." },
                "other": { "type": "string", "description": "Look up the right archive in this installation." },
            })),
            &["left"],
        ),
        tool(
            "kq_get",
            "Read a field or resource",
            ToolKind::Read,
            "Read a typed value at `path` (GFF `A.B[3].C`, 2DA `row.col` or `@label.col`, TLK `strref.field`, SSF `LABEL`). Without `path`, behaves like `kq_cat`.",
            json!({
                "target": { "type": "string", "description": "ResRef, resource file, or `kq-typed-1` JSON." },
                "path": { "type": "string", "description": "Optional field/cell/entry path." },
                "from": { "type": "string", "description": "Read from this container label or archive path." },
            }),
            &["target"],
        ),
        tool(
            "kq_export",
            "Export resource text",
            ToolKind::Read,
            "Export a resource as `kq-typed-1` JSON (`typed`), including LIP tracks, decoded JSON (`json`), or 2DA CSV (`csv`).",
            json!({
                "target": { "type": "string", "description": "ResRef or resource file to export." },
                "format": { "type": "string", "enum": ["typed", "json", "csv"], "description": "Output format (default: typed)." },
                "from": { "type": "string", "description": "Read from this container label or archive path." },
            }),
            &["target"],
        ),
        tool(
            "kq_check_txi",
            "Check TXI metadata",
            ToolKind::Read,
            "Validate an indexed TXI resource or sidecar, including coordinate blocks and supported rendering settings.",
            json!({"target": {"type":"string", "description":"TXI resource name or file path."}}),
            &["target"],
        ),
        tool(
            "kq_kit_build",
            "Build an Odyssey room group",
            ToolKind::Write,
            "Build native LYT, VIS and baked WOK assets from a connected kit; pass dry_run first to preview.",
            json!({
                "kit": { "type": "string", "description": "Connected room kit directory." },
                "offset": { "type": "string", "description": "Optional translation X,Y,Z from source placement." },
                "rotate": { "type": "number", "description": "Optional rotation around the Z axis in degrees before translation." },
                "snap": { "type": "string", "description": "Optional door-hook snap target ROOM:DOOR=X,Y,Z[,BEARING_DEG]." },
                "output": { "type": "string", "description": "New resource directory." },
                "base_git": { "type": "string", "description": "Append door placements to a copy of this area GIT." },
                "dry_run": { "type": "boolean" }
            }),
            &["kit", "output"],
        ),
        tool(
            "kq_kit_export",
            "Export an Odyssey indoor kit",
            ToolKind::Write,
            "Export rooms and material dependencies from a selected module area; pass dry_run first to preview.",
            json!({
                "module": { "type": "string", "description": "Module root." },
                "area": { "type": "string", "description": "Area ResRef." },
                "output": { "type": "string", "description": "New kit directory." },
                "connected": { "type": "boolean", "description": "Export an ordered native room group instead of a standalone Holocron kit." },
                "preserve_tpc": { "type": "boolean", "description": "Keep native TPC bytes and any loose TXI sidecar in a connected kit." },
                "prune_vis": { "type": "boolean", "description": "Drop VIS observers and targets for rooms absent from the LYT in a connected kit." },
                "allow_missing_models": { "type": "boolean", "description": "Record and skip missing MDL/MDX pairs instead of failing." },
                "allow_missing_assets": { "type": "boolean", "description": "Record and skip missing WOK, MDL/MDX, texture/lightmap, and UTD blueprint assets instead of failing." },
                "dry_run": { "type": "boolean" }
            }),
            &["module", "area", "output"],
        ),
        tool(
            "kq_gui_resize_batch",
            "Resize a batch of Odyssey GUI layouts",
            ToolKind::Write,
            "Resize GUI layouts at multiple resolutions and publish a new directory; pass dry_run first to preview.",
            json!({
                "inputs": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "GUI files or indexed resources." },
                "resolutions": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "Target resolutions in WIDTHxHEIGHT form." },
                "output": { "type": "string", "description": "New output directory." },
                "dry_run": { "type": "boolean" }
            }),
            &["inputs", "resolutions", "output"],
        ),
        tool(
            "kq_gui_resize",
            "Resize an Odyssey GUI",
            ToolKind::Write,
            "Resize a GUI layout and its nested controls into an explicit output file; pass dry_run first to preview.",
            json!({
                "target": { "type": "string", "description": "GUI file or indexed resource." },
                "width": { "type": "integer", "minimum": 1, "maximum": 2147483647 },
                "height": { "type": "integer", "minimum": 1, "maximum": 2147483647 },
                "from": { "type": "string", "description": "Source container label or archive path." },
                "output": { "type": "string", "description": "Destination .gui file." },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" }
            }),
            &["target", "width", "height", "output"],
        ),
        tool(
            "kq_txi_set",
            "Edit TXI metadata",
            ToolKind::Write,
            "Edit a scalar directive or coordinate block in a TXI sidecar or native TPC, with an automatic backup on overwrite; pass dry_run first to preview.",
            json!({
                "target": { "type": "string", "description": "TXI resource name or file path, or a native TPC with embedded enabled." },
                "directive": { "type": "string", "description": "Directive name, upperleftcoords, or lowerrightcoords." },
                "value": { "type": "string", "description": "Scalar value or a JSON array of coordinate triples." },
                "from": { "type": "string", "description": "Read from this container label or archive path." },
                "embedded": { "type": "boolean", "description": "Edit the embedded TXI of a native TPC without changing its header or pixel bytes." },
                "output": { "type": "string", "description": "Output .txi or .tpc path." },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" }
            }),
            &["target", "directive", "value", "output"],
        ),
        tool(
            "kq_dialogue_build",
            "Build a native dialogue",
            ToolKind::Write,
            "Build a DLG from ordered starting links, NPC entries, and player replies; pass dry_run first to preview.",
            Value::Object(dialogue_build),
            &["blueprint"],
        ),
        tool(
            "kq_dialogue_graph",
            "Inspect dialogue links",
            ToolKind::Read,
            "List dialogue links, mark dangling targets, and optionally check static cameras or compiled scripts.",
            json!({
                "target": { "type": "string", "description": "DLG resource name or file path." },
                "from": { "type": "string", "description": "Container to read the resource from." },
                "camera_area": { "type": "string", "description": "Area GIT file or ResRef." },
                "camera_from": { "type": "string", "description": "Container to read an indexed GIT from." },
                "scripts": { "type": "boolean", "description": "Check compiled NCS bindings for actions, conditions, end and abort events." },
                "script_module": { "type": "string", "description": "Module where the dialogue runs. Defaults to the indexed DLG's module." },
            }),
            &["target"],
        ),
        tool(
            "kq_dialogue_twine_export",
            "Export dialogue to Twine",
            ToolKind::Read,
            "Read a KotOR dialogue as PyKotor-compatible Twine JSON.",
            json!({
                "target": { "type": "string", "description": "DLG resource name or file path." },
                "from": { "type": "string", "description": "Container to read the resource from." },
            }),
            &["target"],
        ),
        tool(
            "kq_dialogue_twine_import",
            "Build dialogue from Twine",
            ToolKind::Write,
            &format!("Build a new KotOR dialogue from a tagged Twine JSON graph.{WRITE_SUFFIX}"),
            Value::Object(dialogue_import),
            &["story", "resref"],
        ),
        tool(
            "kq_dialogue_twine_apply",
            "Apply Twine dialogue edits",
            ToolKind::Write,
            &format!("Apply passage text and link target edits to the original KotOR dialogue.{WRITE_SUFFIX}"),
            Value::Object(dialogue_apply),
            &["target", "story"],
        ),
        tool(
            "kq_dialogue_redirect",
            "Retarget a dialogue link",
            ToolKind::Write,
            &format!("Update one existing KotOR dialogue link and preserve the other fields.{WRITE_SUFFIX}"),
            Value::Object(dialogue_redirect),
            &["target", "link", "index"],
        ),
        tool(
            "kq_save_metadata",
            "Inspect save metadata",
            ToolKind::Read,
            "Read the save title, location, and play metadata.",
            json!({
                "target": { "type": "string", "description": "Save folder, SAVENFO.res, or SAVEGAME.sav path." },
            }),
            &["target"],
        ),
        tool(
            "kq_save_rename",
            "Rename a save",
            ToolKind::Write,
            "Change the displayed save title. Use output or in_place to write; pass dry_run first to preview.",
            json!({
                "target": { "type": "string", "description": "Save folder, SAVENFO.res, or SAVEGAME.sav path." },
                "title": { "type": "string", "description": "New displayed title." },
                "output": { "type": "string", "description": "Output file path." },
                "in_place": { "type": "boolean" },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" },
                "preserve_gff_layout": { "type": "boolean", "description": "Keep the original GFF layout and reject edits that require rebuilding." },
            }),
            &["target", "title"],
        ),
        tool(
            "kq_save_globals",
            "Inspect save globals",
            ToolKind::Read,
            "Read the named global variables in a KotOR save.",
            json!({
                "target": { "type": "string", "description": "Save folder, GLOBALVARS.res, or SAVEGAME.sav path." },
            }),
            &["target"],
        ),
        tool(
            "kq_save_set_global",
            "Set a save global",
            ToolKind::Write,
            "Change an existing global variable in a KotOR save. Explicit output or in_place is required for writes; pass dry_run first to preview.",
            json!({
                "target": { "type": "string", "description": "Save folder, GLOBALVARS.res, or SAVEGAME.sav path." },
                "name": { "type": "string", "description": "Existing global variable name." },
                "value": { "description": "Boolean, integer from 0 to 255, string, or a location with position and orientation arrays of three numbers each." },
                "output": { "type": "string", "description": "Output file path." },
                "in_place": { "type": "boolean" },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" },
                "preserve_gff_layout": { "type": "boolean", "description": "Keep the original GFF layout and reject edits that require rebuilding." },
            }),
            &["target", "name", "value"],
        ),
        tool(
            "kq_save_party",
            "Inspect a saved party",
            ToolKind::Read,
            "Read the roster, credits, experience, and available companion state from a KotOR save.",
            json!({
                "target": { "type": "string", "description": "Save folder, PARTYTABLE.res, or SAVEGAME.sav path." },
            }),
            &["target"],
        ),
        tool(
            "kq_save_set_party",
            "Set a saved party value",
            ToolKind::Write,
            "Edit credits, experience pool, components, chemicals, or companion influence. Use output or in_place to write; pass dry_run first to preview.",
            json!({
                "target": { "type": "string", "description": "Save folder, PARTYTABLE.res, or SAVEGAME.sav path." },
                "field": { "type": "string", "enum": ["credits", "experience-pool", "components", "chemicals", "influence"] },
                "value": { "type": "integer", "minimum": i32::MIN, "maximum": u32::MAX },
                "npc_slot": { "type": "integer", "minimum": 0, "description": "Required only when changing companion influence." },
                "output": { "type": "string", "description": "Output file path." },
                "in_place": { "type": "boolean" },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" },
                "preserve_gff_layout": { "type": "boolean", "description": "Keep the original GFF layout and reject edits that require rebuilding." },
            }),
            &["target", "field", "value"],
        ),
        tool(
            "kq_save_journal",
            "Inspect a saved journal",
            ToolKind::Read,
            "Read saved quest IDs, states, and timestamps from a KotOR party table.",
            json!({
                "target": { "type": "string", "description": "Save folder, PARTYTABLE.res, or SAVEGAME.sav path." },
            }),
            &["target"],
        ),
        tool(
            "kq_save_set_journal_state",
            "Set a saved quest state",
            ToolKind::Write,
            "Change the state of an existing saved quest. Use output or in_place to write; pass dry_run first to preview.",
            json!({
                "target": { "type": "string", "description": "Save folder, PARTYTABLE.res, or SAVEGAME.sav path." },
                "plot_id": { "type": "string", "description": "Existing quest identifier." },
                "state": { "type": "integer", "minimum": i32::MIN, "maximum": i32::MAX },
                "output": { "type": "string", "description": "Output file path." },
                "in_place": { "type": "boolean" },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" },
                "preserve_gff_layout": { "type": "boolean", "description": "Keep the original GFF layout and reject edits that require rebuilding." },
            }),
            &["target", "plot_id", "state"],
        ),
        tool(
            "kq_save_inventory",
            "Inspect saved inventory",
            ToolKind::Read,
            "List saved inventory items and nested container contents in inventory order.",
            json!({
                "target": { "type": "string", "description": "Save folder, INVENTORY.res, or SAVEGAME.sav path." },
            }),
            &["target"],
        ),
        tool(
            "kq_save_set_inventory",
            "Set a saved inventory value",
            ToolKind::Write,
            "Change an existing stack size or charge count. Use output or in_place to write; pass dry_run first to preview.",
            json!({
                "target": { "type": "string", "description": "Save folder, INVENTORY.res, or SAVEGAME.sav path." },
                "item": { "type": "string", "description": "Zero-based item path separated by dots, e.g. 2.0." },
                "field": { "type": "string", "enum": ["stack-size", "charges"] },
                "value": { "type": "integer", "minimum": 0, "maximum": u16::MAX },
                "output": { "type": "string", "description": "Output file path." },
                "in_place": { "type": "boolean" },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" },
                "preserve_gff_layout": { "type": "boolean", "description": "Keep the original GFF layout and reject edits that require rebuilding." },
            }),
            &["target", "item", "field", "value"],
        ),
        tool(
            "kq_mod_install",
            "Install a KotOR mod",
            ToolKind::Write,
            "Install a tslpatchdata package with the server's installed OdyPatcher. The preview uses a temporary copy of the game and mod; pass dry_run first to preview.",
            json!({
                "package": {"type":"string","description":"Mod folder or tslpatchdata directory."},
                "namespace": {"type":"integer","minimum":0},
                "dry_run": {"type":"boolean"},
                "no_backup": {"type":"boolean"},
            }),
            &["package"],
        ),
        tool(
            "kq_reconstruct",
            "Reconstruct NWScript",
            ToolKind::Read,
            "Propose NSS from an NSS or NCS file, or summarize a source directory. Checks complete compiled bytes. NSS alone uses a local build as reference. No output files are written.",
            json!({
                "target": {"type":"string", "description":"Local NSS, NCS, or directory of NSS files."},
                "nwscript": {"type":"string", "description":"Game routine table. Defaults to the server setting."},
                "game": {"type":"string", "enum":["k1","k2"]},
                "include_dir": {"oneOf":[{"type":"string"},{"type":"array","items":{"type":"string"}}], "description":"Ordered include search roots."},
                "authoritative_ncs": {"type":"string", "description":"Reference binary for one NSS file."},
                "candidate": {"type":"string", "description":"Optional proposed NSS to check against the input file before reconstruction."},
                "limit": {"type":"integer","minimum":1},
                "check_idempotency": {"type":"integer","minimum":0},
                "no_includes": {"type":"boolean"},
                "no_identifiers": {"type":"boolean"},
                "no_constants": {"type":"boolean"},
                "no_syntax": {"type":"boolean"},
                "diff": {"type":"boolean","description":"Include a unified source diff for one NSS input."}
            }),
            &["target", "game"],
        ),
        tool(
            "kq_nss_families",
            "Find shared NWScript helpers",
            ToolKind::Read,
            "Rank recurring helper definitions in one game's Modules directory. Returns exploratory module enrichment, not include provenance.",
            json!({"modules": {"type":"string"}}),
            &["modules"],
        ),
        tool(
            "kq_recover_nss",
            "Recover NWScript includes",
            ToolKind::Read,
            "Return reconstructed source only when odynsscomp reproduces the supplied NCS. Use matching local game files. Names and include boundaries are inferred.",
            json!({
                "source": {"type":"string"},
                "reference": {"type":"string"},
                "includes": {"type":"string"},
                "nwscript": {"type":"string"},
                "game": {"type":"string","enum":["1","2"]},
                "counterpart": {"type":"string","description":"Same-name NSS from another archive to verify against the supplied reference."},
                "emit_spells_include": {"type":"boolean"},
                "emit_creature_include": {"type":"boolean"},
                "emit_treasure_include": {"type":"boolean"},
                "profile": {"type":"string","enum":["stock","conversation","party-gui","party-object","nw-dialog","nw-spells","action-bark","endgame","join","bark","module","pazaak","conversation-5","alignment","credits","destroy-object"]},
            }),
            &["source", "reference", "includes", "nwscript", "game"],
        ),
        tool(
            "kq_compile",
            "Compile NWScript",
            ToolKind::Write,
            "Compile an NSS resource with the server's installed odynsscomp. Writes an NCS to Override or a requested output path; pass dry_run first to preview.",
            json!({
                "target": {"type":"string", "description":"Indexed NSS resource or local source file."},
                "game": {"type":"string", "enum":["k1", "k2"]},
                "output": {"type":"string", "description":"NCS destination file."},
                "dry_run": {"type":"boolean"},
                "no_backup": {"type":"boolean"},
            }),
            &["target"],
        ),
        tool(
            "kq_sound_convert",
            "Convert game audio",
            ToolKind::Write,
            "Extract or convert an audio resource to WAV, MP3 or BMU. Existing output receives an automatic backup; pass dry_run first to preview.",
            json!({
                "target": { "type": "string", "description": "Audio file or indexed WAVE, MP3, or BMU resource." },
                "from": { "type": "string", "description": "Read from this container label or archive path." },
                "format": { "type": "string", "enum": ["wav", "mp3", "bmu"] },
                "output": { "type": "string", "description": "Explicit output file path." },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" },
            }),
            &["target", "format", "output"],
        ),
        tool(
            "kq_generate_patch",
            "Generate a TSLPatcher package",
            ToolKind::Write,
            "Compare selected resources or scan for changes in two installations of the same game. Provide module or modules to scope GFF changes to specific MOD archives. Writes a new package directory; pass dry_run first to preview.",
            json!({
                "base": { "type": "string", "description": "Original installation root." },
                "modified": { "type": "string", "description": "Modified installation root." },
                "output": { "type": "string", "description": "New package directory." },
                "resources": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "Resource names with extensions. Omit when scan is true." },
                "module": { "type": "string", "description": "Compare GFF changes inside one .mod archive, such as study.mod." },
                "modules": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "Compare GFF changes in multiple MOD archives. Omit module when using modules." },
                "scan": { "type": "boolean", "description": "Discover resources in the selected archive or in Override and the root talk table. Omit resources when enabled." },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean", "description": "Accepted for write-tool compatibility. Package output is always a fresh directory." },
            }),
            &["base", "modified", "output"],
        ),
        tool(
            "kq_set",
            "Edit a resource value",
            ToolKind::Write,
            &set_desc,
            Value::Object(set_p),
            &["target", "path", "value"],
        ),
        tool(
            "kq_unset",
            "Delete a field or clear a slot",
            ToolKind::Write,
            &unset_desc,
            Value::Object(unset_p),
            &["target", "path"],
        ),
        tool(
            "kq_add",
            "Append list struct, row, entry, or member",
            ToolKind::Write,
            &add_desc,
            Value::Object(add_p),
            &["target", "path", "json"],
        ),
        tool(
            "kq_journal_show",
            "Inspect a module journal",
            ToolKind::Read,
            "List quest categories, entry states, localized text and Odyssey plot metadata.",
            json!({
                "target": { "type": "string", "description": "JRL resource name or file path." },
                "from": { "type": "string", "description": "Container to read the resource from." },
            }),
            &["target"],
        ),
        tool(
            "kq_journal_set_end",
            "Set journal entry completion",
            ToolKind::Write,
            &format!("Set the completion flag on an existing quest entry.{WRITE_SUFFIX}"),
            Value::Object(journal_end),
            &["target", "quest", "entry", "state"],
        ),
        tool(
            "kq_scene_list",
            "List placed scene entities",
            ToolKind::Read,
            "List placed entities across all nine Odyssey area GIT lists, optionally filtered by kind.",
            json!({
                "target": { "type": "string", "description": "Area GIT resource name, binary file, or kq-typed-1 JSON." },
                "from": { "type": "string", "description": "Container to read the GIT from." },
                "kind": { "type": "string", "enum": scene_kinds, "description": "Optional entity category filter." },
            }),
            &["target"],
        ),
        tool(
            "kq_scene_transform",
            "Transform a placed scene entity",
            ToolKind::Write,
            &format!("Move or rotate a placed entity in an area GIT without altering unrelated fields.{WRITE_SUFFIX}"),
            Value::Object(scene_transform),
            &["target", "kind", "index"],
        ),
        tool(
            "kq_scene_remove",
            "Remove a placed scene entity",
            ToolKind::Write,
            &format!("Remove a placed entity from an area GIT by kind and index.{WRITE_SUFFIX}"),
            Value::Object(scene_remove),
            &["target", "kind", "index"],
        ),
        tool("kq_faction_show", "Read saved faction reputations", ToolKind::Read, "Read faction slots and directional reputation records from a save folder, SAVEGAME.sav or loose FAC.", json!({"target":{"type":"string"}}), &["target"]),
        tool("kq_faction_set_reputation", "Edit a saved faction reputation", ToolKind::Write, "Update how one faction perceives another in a save capsule or loose FAC; pass dry_run first to preview.", Value::Object(faction_write), &["target","observer","subject","value"]),
        tool("kq_area_lighting_set", "Set area lighting", ToolKind::Write, "Edit native ARE sun and dynamic lighting or sun fog; pass dry_run first to preview.", Value::Object(area_lighting_p), &["target","lighting"]),
        tool("kq_area_audio_set", "Set area audio", ToolKind::Write, "Edit native GIT area music, ambient sounds and audio properties; pass dry_run first to preview.", Value::Object(area_audio_p), &["target","audio"]),
        tool("kq_area_map_set", "Calibrate an area automap", ToolKind::Write, "Write native ARE map and world anchors, north axis, resolution and zoom; pass dry_run first to preview.", Value::Object(area_map_p), &["target","calibration"]),
        tool("kq_waypoint_build", "Build a waypoint blueprint", ToolKind::Write, "Build a reusable native UTW with a name and map note; pass dry_run first to preview.", Value::Object(waypoint_build_p), &["blueprint"]),
        tool(
            "kq_waypoint_add",
            "Place a named waypoint",
            ToolKind::Write,
            "Append a native waypoint to an area GIT; pass dry_run first to preview.",
            Value::Object(waypoint_p),
            &["target", "waypoint"],
        ),
        tool("kq_camera_add", "Place an area camera", ToolKind::Write, "Append a native camera to an area GIT; pass dry_run first to preview.", Value::Object(camera_p), &["target", "camera"]),
        tool("kq_trigger_build", "Build a trigger blueprint", ToolKind::Write, "Build a generic scripted or transition UTT blueprint; pass dry_run first to preview.", Value::Object(trigger_build_p), &["blueprint"]),
        tool("kq_sound_build", "Build a sound emitter blueprint", ToolKind::Write, "Build a native UTS; pass dry_run first to preview.", Value::Object(sound_build_p), &["blueprint"]),
        tool("kq_sound_add", "Place a sound emitter", ToolKind::Write, "Append a native sound emitter to an area GIT; pass dry_run first to preview.", Value::Object(sound_add_p), &["target","sound"]),
        tool("kq_door_build", "Build a door blueprint", ToolKind::Write, "Build a native UTD using a genericdoors.2da row; pass dry_run first to preview.", Value::Object(door_build_p), &["blueprint"]),
        tool("kq_encounter_build", "Build an encounter blueprint", ToolKind::Write, "Build a native UTE with UTC spawn entries and optional respawn settings; pass dry_run first to preview.", Value::Object(encounter_build_p), &["blueprint"]),
        tool("kq_encounter_add", "Place a native encounter", ToolKind::Write, "Append an encounter with activation geometry and spawn points to an area GIT; pass dry_run first to preview.", Value::Object(encounter_p), &["target", "encounter"]),
        tool("kq_creature_build", "Build a creature blueprint", ToolKind::Write, "Build a single-class NPC UTC; pass dry_run first to preview.", Value::Object(creature_build_p), &["blueprint"]),
        tool("kq_creature_add", "Place a native creature", ToolKind::Write, "Append a creature to an area GIT; pass dry_run first to preview.", Value::Object(creature_p), &["target", "creature"]),
        tool("kq_store_build", "Build a store blueprint", ToolKind::Write, "Build a native UTM with stock and pricing; pass dry_run first to preview.", Value::Object(store_build_p), &["blueprint"]),
        tool("kq_store_add", "Place a native store", ToolKind::Write, "Append a store to an area GIT; pass dry_run first to preview.", Value::Object(store_p), &["target", "store"]),
        tool("kq_item_build", "Build an item blueprint", ToolKind::Write, "Build a native UTI blueprint; pass dry_run first to preview.", Value::Object(item_build_p), &["blueprint"]),
        tool("kq_placeable_build", "Build a placeable blueprint", ToolKind::Write, "Build a native UTP blueprint; pass dry_run first to preview.", Value::Object(placeable_build_p), &["blueprint"]),
        tool("kq_door_add", "Place a door", ToolKind::Write, "Append a native door to an area GIT; pass dry_run first to preview.", Value::Object(door_p), &["target", "door"]),
        tool("kq_placeable_add", "Place a placeable", ToolKind::Write, "Append a native placeable to an area GIT; pass dry_run first to preview.", Value::Object(placeable_p), &["target", "placeable"]),
        tool(
            "kq_area_build",
            "Build an area resource",
            ToolKind::Write,
            "Build a standalone native K1/K2 ARE resource from a JSON spec or file; pass dry_run first to preview.",
            json!({
                "input": { "type": "string", "description": "Path to an area JSON spec file (or use inline `spec`)." },
                "spec": { "type": "object", "description": "Inline area JSON spec: game, tag, name, and optional rooms, camera_style, fog, lighting, scripts, grass, map, and flags." },
                "output": { "type": "string", "description": "Destination .are file path." },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" }
            }),
            &["output"],
        ),
        tool(
            "kq_module_build",
            "Build module scaffolding",
            ToolKind::Write,
            "Build native K1/K2 module scaffolding (IFO, ARE, GIT, LYT, VIS) as a .mod/.erf/.rim archive or loose directory from a JSON spec or file; pass dry_run first to preview.",
            json!({
                "input": { "type": "string", "description": "Path to a module JSON spec file (or use inline `spec`)." },
                "spec": { "type": "object", "description": "Inline module JSON spec: game, area, name, rooms, and optional entry_position, entry_bearing_deg, scripts, tag, camera_style, default_env_map." },
                "output": { "type": "string", "description": "Destination .mod/.erf/.rim archive or loose directory." },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" }
            }),
            &["output"],
        ),
        tool(
            "kq_module_entry",
            "Edit a module entry point",
            ToolKind::Write,
            "Set the entry area, position, or facing in a native IFO; pass dry_run first to preview.",
            Value::Object(module_entry_p),
            &["target", "entry"],
        ),
        tool(
            "kq_layout_build",
            "Build layout and visibility resources",
            ToolKind::Write,
            "Build a native LYT/VIS pair from a JSON description in a new directory; pass dry_run first to preview.",
            json!({
                "source": { "type": "object", "description": "Layout description: resref, rooms, optional tracks, obstacles, door_hooks, file_dependency and directed visibility map." },
                "output": { "type": "string", "description": "New directory in an existing parent." },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" }
            }),
            &["source", "output"],
        ),
        tool(
            "kq_key_pack",
            "Build KEY and BIF archives",
            ToolKind::Write,
            "Build chitin.key and data/*.bif from one directory per BIF in a new output root; pass dry_run first to preview.",
            json!({
                "input": { "type": "string", "description": "Directory containing BIF stem subdirectories of resref.ext files." },
                "output": { "type": "string", "description": "New directory outside the input tree in an existing parent." },
                "dry_run": { "type": "boolean", "description": "Validate and report sizes without creating files." },
                "no_backup": { "type": "boolean", "description": "Compatibility flag for fresh output." }
            }),
            &["input","output"],
        ),
        tool(
            "kq_trigger_add",
            "Place a polygon trigger",
            ToolKind::Write,
            "Append a native trigger referencing an existing UTT to an area GIT; pass dry_run first to preview.",
            Value::Object(trigger_p),
            &["target", "trigger"],
        ),
        tool(
            "kq_init_game",
            "Create a Sky Study game root",
            ToolKind::Write,
            "Generate an original scene for one game edition in a new directory; pass dry_run first to preview.",
            json!({
                "game": { "type": "string", "enum": ["k1","k2"], "description": "Game edition." },
                "output": { "type": "string", "description": "New directory in an existing parent." },
                "layout": { "type": "string", "description": "Path to names-only retail layout JSON." },
                "menu": { "type": "boolean", "description": "Include the original title screen for compatible runtimes." },
                "dry_run": { "type": "boolean", "description": "List the files and directories to create." },
                "no_backup": { "type": "boolean", "description": "Accepted for write-tool compatibility. This operation only creates a fresh root." }
            }),
            &["game","output"],
        ),
        tool(
            "kq_model_build",
            "Build an Odyssey model",
            ToolKind::Write,
            "Encode a supported PC Odyssey model in a fresh directory. Use ascii or model-json for supported grouped geometry and animation, or json for a single Tile mesh. Model JSON rebuilds through the PC model writer and may regenerate binary metadata; pass dry_run first to preview.",
            json!({
                "game": { "type": "string", "enum": ["k1", "k2"] },
                "input": { "type": "string", "description": "Path to a mesh JSON, decoded MDL JSON, ASCII MDL, Wavefront OBJ, glTF 2.0 JSON, or binary GLB v2." },
                "input_format": { "type": "string", "enum": ["json", "ascii", "model-json", "obj", "gltf", "glb"], "default": "json" },
                "preserve_bounds": { "type": "boolean", "description": "Keep explicit bounds and radii from model-json input." },
                "preserve_mesh_statistics": { "type": "boolean", "description": "Keep stored centroids and surface areas from model-json input." },
                "preserve_ascii_statistics": { "type": "boolean", "description": "Keep explicit ASCII bounds, radii, mesh centroids, and surface areas." },
                "controller_metadata_from": { "type": "string", "description": "Original PC MDL whose unchanged controller records supply native metadata." },
                "node_numbering_from": { "type": "string", "description": "Standalone original PC MDL that supplies node IDs and name order." },
                "controller_layout_from": { "type": "string", "description": "Original PC MDL with companion MDX whose physical layout receives controller edits." },
                "mdx_layout_from": { "type": "string", "description": "Original PC MDL with companion MDX that supplies vertex offsets and padding. Model JSON uses its stored vertex rows." },
                "face_metadata_from": { "type": "string", "description": "Original PC MDL that supplies face planes and neighbors for unchanged mesh geometry." },
                "supermodel": { "type": "string", "description": "PC binary MDL named by the ASCII or model-json input." },
                "output": { "type": "string", "description": "Fresh directory under an existing parent." },
                "dry_run": { "type": "boolean", "description": "Validate and report encoded sizes without writing." },
                "no_backup": { "type": "boolean", "description": "Compatibility flag for fresh output." }
            }),
            &["game", "input", "output"],
        ),
        tool(
            "kq_layout_position_set",
            "Edit an Odyssey layout position",
            ToolKind::Write,
            "Change the XYZ position of a row in an existing LYT. Use preserve_source to keep unrelated bytes. It edits only the LYT. To check the destination, pass dry_run first to preview.",
            json!({
                "target": { "type":"string", "description":"LYT path or indexed resource name." },
                "from": { "type":"string", "description":"Read from this archive or module." },
                "section": { "type":"string", "enum":["room","track","obstacle","door-hook"] },
                "index": { "type":"integer", "minimum":0, "description":"Zero-based placement index." },
                "position": { "type":"array", "items":{"type":"number"}, "minItems":3, "maxItems":3 },
                "compatible": { "type":"boolean", "description":"Accept stock LYT containing text after donelayout." },
                "preserve_source": { "type":"boolean", "description":"Replace changed coordinate tokens only." },
                "output": { "type":"string", "description":"Destination .lyt file." },
                "to": { "type":"string", "description":"Install destination override or module:<name>. Use this or output." },
                "dry_run": { "type":"boolean" },
                "no_backup": { "type":"boolean" }
            }),
            &["target","section","index","position"],
        ),
        tool(
            "kq_model_header_set",
            "Edit a PC Odyssey model header",
            ToolKind::Write,
            "Set fog or animation scale on an existing binary MDL while preserving its other bytes; pass dry_run first to preview.",
            json!({
                "target": { "type": "string", "description": "Binary MDL path or indexed resource name." },
                "from": { "type": "string", "description": "Read from this archive or module." },
                "affected_by_fog": { "type": "boolean" },
                "animation_scale": { "type": "number" },
                "output": { "type": "string", "description": "Destination .mdl file." },
                "to": { "type": "string", "description": "Install destination (override or module:<name>). Use this or output." },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" }
            }),
            &["target"],
        ),
        tool(
            "kq_model_material_set",
            "Replace a PC Odyssey model texture",
            ToolKind::Write,
            "Replace a diffuse texture or lightmap reference in all matching meshes of an existing binary MDL; pass dry_run first to preview.",
            json!({
                "target": { "type": "string", "description": "Binary MDL path or indexed resource name." },
                "from": { "type": "string", "description": "Read from this archive or module." },
                "slot": { "type": "string", "enum": ["diffuse", "lightmap"] },
                "old": { "type": "string", "description": "Existing texture ResRef to match, ignoring case." },
                "new": { "type": "string", "description": "Replacement texture ResRef." },
                "output": { "type": "string", "description": "Destination .mdl file." },
                "to": { "type": "string", "description": "Install destination (override or module:<name>). Use this or output." },
                "dry_run": { "type": "boolean" },
                "no_backup": { "type": "boolean" }
            }),
            &["target", "slot", "old", "new"],
        ),
        tool(
            "kq_ltr_edit",
            "Edit KotOR name probabilities",
            ToolKind::Write,
            "Set specific probabilities in a native KotOR LTR while preserving every other value. Pass output for a loose file or to for an install destination, and pass dry_run first to preview.",
            json!({
                "input": { "type": "string", "description": "An LTR path or resource name in the install." },
                "from": { "type": "string", "description": "Read from this indexed container." },
                "output": { "type": "string", "description": "Destination LTR file." },
                "to": { "type": "string", "description": "Install destination: override or module:<name>." },
                "edits": { "type": "array", "minItems": 1, "items": {
                    "type": "object", "additionalProperties": false,
                    "properties": {
                        "context": { "type": "string", "maxLength": 2, "description": "Zero, one or two preceding characters." },
                        "position": { "type": "string", "enum": ["start", "middle", "end"] },
                        "letter": { "type": "string", "minLength": 1, "maxLength": 1 },
                        "chance": { "type": "number", "minimum": 0, "maximum": 1 }
                    },
                    "required": ["position", "letter", "chance"]
                } },
                "dry_run": { "type": "boolean", "description": "Validate and preview without writing." },
                "no_backup": { "type": "boolean", "description": "Skip backing up an existing destination." }
            }),
            &["input", "edits"],
        ),
        tool(
            "kq_path_build",
            "Build a native Odyssey path graph",
            ToolKind::Write,
            "Encode path points and directed destinations from a JSON file; pass dry_run first to preview.",
            json!({
                "file": { "type": "string", "description": "Path graph JSON file." },
                "output": { "type": "string", "description": "Output .pth path." },
                "dry_run": { "type": "boolean", "description": "Validate without writing." },
                "no_backup": { "type": "boolean", "description": "Skip backing up an existing output." }
            }),
            &["file", "output"],
        ),
        tool(
            "kq_walkmesh_build",
            "Build an Odyssey walkmesh",
            ToolKind::Write,
            "Build a native .wok, .dwk, or .pwk from typed JSON; pass dry_run first to preview.",
            json!({
                "file": { "type": "string", "description": "Path to a JSON file with vertices, triangles, and optional position, an ASCII WOK/PWK/combined MDLOps DWK, a Wavefront OBJ, a glTF 2.0 JSON, or a binary GLB v2." },
                "input_format": { "type": "string", "enum": ["json", "ascii", "obj", "gltf", "glb"], "description": "Default json. Use ascii for supported WOK, PWK and DWK text, obj for Wavefront OBJ, gltf for glTF 2.0 JSON, or glb for binary GLB v2." },
                "door_state": { "type": "string", "enum": ["closed", "open1", "open2"], "description": "Required for ASCII DWK output. Select one collision state from the combined file." },
                "output": { "type": "string", "description": "Output area (.wok), door (.dwk), or placeable (.pwk) walkmesh path." },
                "dry_run": { "type": "boolean", "description": "Validate and report the encoded size without writing." },
                "no_backup": { "type": "boolean", "description": "Skip backing up an existing walkmesh." }
            }),
            &["file", "output"],
        ),
        tool(
            "kq_flipbook_build",
            "Build an Odyssey TPC flipbook",
            ToolKind::Write,
            "Build a native TPC flipbook from ordered DDS or TGA frames or a TGA sprite sheet, and pass dry_run first to preview.",
            json!({
                "frames": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "DDS frame paths, or TGA paths with compression, in playback order. Supply frames or sheet." },
                "sheet": { "type": "string", "description": "TGA sprite sheet path. Supply sheet or frames." },
                "compression": { "type": "string", "enum": ["bc1", "bc3"], "description": "TGA frame compression (sheet default is BC3)." },
                "columns": { "type": "integer", "minimum": 1, "maximum": 65535 },
                "rows": { "type": "integer", "minimum": 1, "maximum": 65535 },
                "fps": { "type": "number", "exclusiveMinimum": 0 },
                "trim_mip_tail": { "type": "boolean", "description": "Omit DDS tail mips that Odyssey cannot store in rectangular frames." },
                "alpha_test": { "type": "number", "description": "Optional common alpha-test value." },
                "txi": { "type": "string", "description": "Optional TXI sidecar for other texture settings." },
                "output": { "type": "string", "description": "Destination .tpc file." },
                "dry_run": { "type": "boolean", "description": "Preview without writing." },
                "no_backup": { "type": "boolean", "description": "Skip backing up existing output." }
            }),
            &["columns", "rows", "fps", "output"],
        ),
        tool(
            "kq_cubemap_build",
            "Build an Odyssey TPC cubemap",
            ToolKind::Write,
            "Build a native TPC cubemap from six DDS or TGA faces, or a TGA strip, in Odyssey file order, and pass dry_run first to preview.",
            json!({
                "faces": { "type": "array", "items": { "type": "string" }, "minItems": 6, "maxItems": 6, "description": "Six DDS face paths, or six TGA face paths with compression, in native file order." },
                "sheet": { "type": "string", "description": "TGA strip with six square faces in a row or column. Use instead of faces." },
                "compression": { "type": "string", "enum": ["bc1", "bc3"], "description": "Compress TGA faces and generate their mip chains. Defaults to BC3 for a sheet." },
                "alpha_test": { "type": "number", "description": "Optional common alpha-test value." },
                "txi": { "type": "string", "description": "Optional TXI sidecar for other texture settings." },
                "output": { "type": "string", "description": "Destination .tpc file." },
                "dry_run": { "type": "boolean", "description": "Preview without writing." },
                "no_backup": { "type": "boolean", "description": "Skip backing up existing output." }
            }),
            &["output"],
        ),
        tool(
            "kq_texture_convert",
            "Convert a texture",
            ToolKind::Write,
            "Convert TGA to TPC, export a TGA mip, or interchange compressed TPC and DDS. Select one native cubemap face or flipbook frame, and pass dry_run first to preview.",
            json!({
                "input": { "type": "string", "description": "Source file or indexed texture resource." },
                "from": { "type": "string", "description": "Container to read the indexed texture from." },
                "to": { "type": "string", "enum": ["tga", "tpc", "dds", "bioware-dds", "txi"], "description": "Output format. dds is Microsoft DDS and bioware-dds uses the compact native header." },
                "txi": { "type": "string", "description": "Optional TXI sidecar to embed in a 2D TPC output." },
                "output": { "type": "string", "description": "Output file." },
                "level": { "type": "integer", "minimum": 0, "description": "Source mip level to export as TGA, default 0." },
                "face": { "type": "integer", "minimum": 0, "maximum": 5, "description": "TPC cubemap face in native file order." },
                "frame": { "type": "integer", "minimum": 0, "description": "TPC flipbook frame in native file order. Use this or face." },
                "compatible": { "type": "boolean", "description": "For flipbooks, recover a missing fps value from legacy fp metadata." },
                "cube_strip": { "type": "boolean", "description": "Export all six cubemap faces as a native-order vertical TGA strip." },
                "sheet": { "type": "boolean", "description": "Export all flipbook frames to one TGA sheet. Use instead of frame or face." },
                "compression": { "type": "string", "enum": ["bc1", "bc3"], "description": "Compress a TGA source for TPC or DDS output." },
                "mipmaps": { "type": "boolean", "description": "Generate a full mip chain when compressing TGA artwork." },
                "dry_run": { "type": "boolean", "description": "Preview without writing." },
                "no_backup": { "type": "boolean", "description": "Skip backing up existing output." }
            }),
            &["input", "to", "output"],
        ),
        tool(
            "kq_new",
            "Create blank or cloned resource",
            ToolKind::Write,
            &new_desc,
            Value::Object(new_p),
            &["type", "resref"],
        ),
        tool(
            "kq_import",
            "Import typed JSON, CSV, or native bytes",
            ToolKind::Write,
            &import_desc,
            Value::Object(import_p),
            &["file"],
        ),
        tool(
            "kq_pack",
            "Pack directory into archive",
            ToolKind::Write,
            &pack_desc,
            json!({
                "dir": { "type": "string", "description": "Source directory of resource files." },
                "output": { "type": "string", "description": "Output archive path (`.mod`, `.erf`, `.rim`, `.sav`)." },
                "kind": { "type": "string", "enum": ["erf", "mod", "sav", "hak", "rim"], "description": "Explicit archive header kind. Defaults to the output extension." },
                "preserve_names": { "type": "boolean", "description": "Store valid filename stems as exact archive names, including internal spaces and original case." },
                "dry_run": { "type": "boolean", "description": "Preview packed count without writing." },
                "no_backup": { "type": "boolean", "description": "Skip backing up an existing archive." },
            }),
            &["dir", "output"],
        ),
        tool(
            "kq_unpack",
            "Unpack archive to directory",
            ToolKind::Write,
            &unpack_desc,
            json!({
                "archive": { "type": "string", "description": "Archive file path or install container label." },
                "output": { "type": "string", "description": "Destination directory for extracted files." },
                "key_file": { "type": "string", "description": "KEY file to resolve member names when extracting one BIF." },
                "filter": { "type": "string", "description": "Case-insensitive member ResRef or filename pattern. Use * and ? as wildcards, or plain text for a substring." },
                "preserve_names": { "type": "boolean", "description": "Keep exact member name spelling when extracting an ERF-family or RIM archive." },
                "dry_run": { "type": "boolean", "description": "List entries without extracting." },
            }),
            &["archive", "output"],
        ),
        tool(
            "kq_rm",
            "Remove resource from Override or container",
            ToolKind::Write,
            &rm_desc,
            json!({
                "resref": { "type": "string", "description": "Resource `<resref>.<ext>` to remove." },
                "from": { "type": "string", "description": "Target container label, archive path, or `override`." },
                "dry_run": { "type": "boolean", "description": "Preview removal without deleting." },
                "no_backup": { "type": "boolean", "description": "Skip automatic backup before removing." },
            }),
            &["resref", "from"],
        ),
    ]
}

/// Typed accessors over a tool's `arguments` object that reject wrong types
/// and unknown keys with a message the model can act on.
struct ToolArgs<'a> {
    map: &'a Map<String, Value>,
}

impl<'a> ToolArgs<'a> {
    fn str(&self, key: &str) -> Result<Option<&'a str>, String> {
        match self.map.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.as_str())),
            Some(_) => Err(format!("`{key}` must be a string")),
        }
    }

    fn bool(&self, key: &str) -> Result<bool, String> {
        match self.map.get(key) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(format!("`{key}` must be a boolean")),
        }
    }

    fn uint(&self, key: &str) -> Result<Option<u64>, String> {
        match self.map.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_u64()
                .map(Some)
                .ok_or_else(|| format!("`{key}` must be a non-negative integer")),
        }
    }

    fn f64(&self, key: &str) -> Result<Option<f64>, String> {
        match self.map.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_f64()
                .filter(|n| n.is_finite())
                .map(Some)
                .ok_or_else(|| format!("`{key}` must be a finite number")),
        }
    }

    fn strs(&self, key: &str) -> Result<Vec<&'a str>, String> {
        match self.map.get(key) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::String(s)) => Ok(vec![s.as_str()]),
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| {
                    v.as_str()
                        .ok_or_else(|| format!("`{key}` must be an array of strings"))
                })
                .collect(),
            Some(_) => Err(format!("`{key}` must be an array of strings")),
        }
    }
}

/// Build argv for a tool call. Option values are passed as `--flag=value`
/// and positionals follow `--`, so a value that starts with `-` can never be
/// read as a flag.
pub fn build_argv(
    name: &str,
    args: &Map<String, Value>,
    defaults: &Defaults,
) -> Result<Vec<String>, String> {
    let schema = tool_definitions()
        .into_iter()
        .find(|t| t["name"] == name)
        .ok_or_else(|| format!("unknown tool: {name}"))?;
    let props = schema["inputSchema"]["properties"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    for key in args.keys() {
        if !props.contains_key(key) {
            return Err(format!("unknown argument `{key}` for {name}"));
        }
    }
    for req in schema["inputSchema"]["required"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let key = req.as_str().unwrap_or_default();
        if !matches!(args.get(key), Some(v) if !v.is_null()) {
            return Err(format!("missing required argument `{key}` for {name}"));
        }
    }

    let a = ToolArgs { map: args };
    let mut argv: Vec<String> = vec!["--color=never".into()];

    let install = a
        .str("install")?
        .map(PathBuf::from)
        .or_else(|| defaults.install.clone());
    if let Some(p) = install {
        argv.push(format!("--install={}", p.display()));
    }
    if let Some(path) = a.str("nwscript")? {
        argv.push(format!("--nwscript={path}"));
    } else if let Some(p) = &defaults.nwscript {
        argv.push(format!("--nwscript={}", p.display()));
    }
    if defaults.no_cache {
        argv.push("--no-cache".into());
    }

    let opt = |argv: &mut Vec<String>, flag: &str, v: Option<&str>| {
        if let Some(v) = v {
            argv.push(format!("--{flag}={v}"));
        }
    };
    let flag = |argv: &mut Vec<String>, flag: &str, on: bool| {
        if on {
            argv.push(format!("--{flag}"));
        }
    };
    let texture_build_options =
        |argv: &mut Vec<String>, args: &ToolArgs<'_>| -> Result<(), String> {
            if let Some(value) = args.map.get("alpha_test").filter(|value| !value.is_null()) {
                let value = value
                    .as_f64()
                    .ok_or_else(|| "`alpha_test` must be a number".to_string())?;
                argv.push(format!("--alpha-test={value}"));
            }
            opt(argv, "txi", args.str("txi")?);
            opt(argv, "output", args.str("output")?);
            flag(argv, "dry-run", args.bool("dry_run")?);
            flag(argv, "no-backup", args.bool("no_backup")?);
            Ok(())
        };
    let mut positionals: Vec<String> = Vec::new();

    match name {
        "kq_module_check" => {
            argv.push("module-check".into());
            flag(&mut argv, "all-areas", a.bool("all_areas")?);
            flag(&mut argv, "links", a.bool("links")?);
            flag(&mut argv, "blueprints", a.bool("blueprints")?);
            flag(&mut argv, "audio", a.bool("audio")?);
            flag(&mut argv, "sound-emitters", a.bool("sound_emitters")?);
            flag(&mut argv, "dialogues", a.bool("dialogues")?);
            flag(&mut argv, "dialogue-cameras", a.bool("dialogue_cameras")?);
            flag(&mut argv, "layout", a.bool("layout")?);
            flag(&mut argv, "layout-compatible", a.bool("layout_compatible")?);
            flag(&mut argv, "layout-models", a.bool("layout_models")?);
            flag(&mut argv, "scripts", a.bool("scripts")?);
            positionals.extend(a.str("module")?.map(str::to_owned));
        }
        "kq_layout_check" => {
            argv.push("layout-check".into());
            flag(&mut argv, "walkmeshes", a.bool("walkmeshes")?);
            flag(&mut argv, "models", a.bool("models")?);
            flag(&mut argv, "compatible", a.bool("compatible")?);
            opt(&mut argv, "area", a.str("area")?);
            opt(&mut argv, "module", a.str("module")?);
            for key in ["lyt", "vis"] {
                positionals.extend(a.str(key)?.map(str::to_owned));
            }
        }
        "kq_info" => {
            argv.push("info".into());
            flag(&mut argv, "by-type", a.bool("by_type")?);
        }
        "kq_ls" => {
            argv.push("ls".into());
            filters(&mut argv, &a)?;
            flag(&mut argv, "loaded", a.bool("loaded")?);
            argv.push(format!("--limit={}", a.uint("limit")?.unwrap_or(200)));
            positionals.extend(a.str("pattern")?.map(str::to_string));
        }
        "kq_which" => {
            argv.push("which".into());
            opt(&mut argv, "type", a.str("type")?);
            positionals.extend(a.str("resref")?.map(str::to_string));
        }
        "kq_cat" => {
            argv.push("cat".into());
            opt(&mut argv, "type", a.str("type")?);
            opt(&mut argv, "format", a.str("format")?);
            opt(&mut argv, "supermodel", a.str("supermodel")?);
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "module", a.str("module")?);
            opt(&mut argv, "tag", a.str("tag")?);
            flag(&mut argv, "disasm", a.bool("disasm")?);
            if let Some(f) = a.str("format")? {
                if !matches!(
                    f,
                    "json"
                        | "gron"
                        | "outline"
                        | "mdl-ascii"
                        | "mdl-ascii-pykotor"
                        | "walkmesh-source"
                        | "walkmesh-ascii"
                        | "obj"
                        | "gltf"
                        | "glb"
                ) {
                    return Err(format!(
                        "`format` must be json, gron, outline, mdl-ascii, mdl-ascii-pykotor, walkmesh-source, walkmesh-ascii, obj, gltf, or glb (got {f})"
                    ));
                }
                if f == "glb" {
                    argv.push("--base64".into());
                }
            }
            if a.str("resref")?.is_none() && a.str("tag")?.is_none() {
                return Err("kq_cat needs `resref` or `tag`".into());
            }
            positionals.extend(a.str("resref")?.map(str::to_string));
        }
        "kq_grep" => {
            argv.push("grep".into());
            filters(&mut argv, &a)?;
            flag(&mut argv, "ignore-case", a.bool("ignore_case")?);
            flag(&mut argv, "fixed-strings", a.bool("fixed_strings")?);
            flag(
                &mut argv,
                "files-with-matches",
                a.bool("files_with_matches")?,
            );
            flag(&mut argv, "loaded", a.bool("loaded")?);
            if let Some(n) = a.uint("context")? {
                argv.push(format!("--context={n}"));
            }
            argv.push(format!("--limit={}", a.uint("limit")?.unwrap_or(50)));
            positionals.extend(a.str("pattern")?.map(str::to_string));
            positionals.extend(a.str("name_glob")?.map(str::to_string));
        }
        "kq_graph" => {
            argv.push("graph".into());
            filters(&mut argv, &a)?;
            opt(&mut argv, "format", a.str("format")?);
            flag(&mut argv, "no-assets", a.bool("no_assets")?);
            flag(&mut argv, "missing", a.bool("missing")?);
            if let Some(n) = a.uint("depth")? {
                argv.push(format!("--depth={n}"));
            }
            argv.push(format!("--limit={}", a.uint("limit")?.unwrap_or(200)));
            positionals.extend(a.str("name")?.map(str::to_string));
        }
        "kq_delta" => {
            argv.push("delta".into());
            // Schema keys are validated above. Never forward arbitrary Git arguments.
            for (key, prop) in &props {
                if !args.contains_key(key) || matches!(key.as_str(), "install" | "left" | "right") {
                    continue;
                }
                let long = if key == "context" {
                    "context-lines".into()
                } else {
                    key.replace('_', "-")
                };
                match prop["type"].as_str() {
                    Some("boolean") => flag(&mut argv, &long, a.bool(key)?),
                    Some("integer") => {
                        if let Some(n) = a.uint(key)? {
                            argv.push(format!("--{long}={n}"));
                        }
                    }
                    Some("array") => {
                        for value in a.strs(key)? {
                            opt(&mut argv, &long, Some(value));
                        }
                    }
                    _ => opt(&mut argv, &long, a.str(key)?),
                }
            }
            positionals.extend(a.str("left")?.map(str::to_string));
            positionals.extend(a.str("right")?.map(str::to_string));
        }
        "kq_install_layout" => {
            argv.push("install-layout".into());
            flag(&mut argv, "table-shapes", a.bool("table_shapes")?);
            flag(&mut argv, "room-shapes", a.bool("room_shapes")?);
            flag(&mut argv, "audio-shapes", a.bool("audio_shapes")?);
            flag(
                &mut argv,
                "camera-model-shapes",
                a.bool("camera_model_shapes")?,
            );
            flag(&mut argv, "talk-table-shape", a.bool("talk_table_shape")?);
            flag(&mut argv, "all-files", a.bool("all_files")?);
            opt(&mut argv, "output", a.str("output")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
        }
        "kq_install_diff" => {
            argv.push("install-diff".into());
            inventory_flags(&mut argv, &a)?;
            filters(&mut argv, &a)?;
            positionals.extend(a.str("other")?.map(str::to_owned));
            positionals.extend(a.str("pattern")?.map(str::to_owned));
        }
        "kq_module_diff" => {
            argv.push("module-diff".into());
            inventory_flags(&mut argv, &a)?;
            opt(&mut argv, "other", a.str("other")?);
            positionals.extend(a.str("left")?.map(str::to_owned));
            positionals.extend(a.str("right")?.map(str::to_owned));
        }
        "kq_get" => {
            argv.push("get".into());
            opt(&mut argv, "from", a.str("from")?);
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.extend(a.str("path")?.map(str::to_string));
        }
        "kq_export" => {
            argv.push("export".into());
            opt(&mut argv, "from", a.str("from")?);
            if let Some(f) = a.str("format")? {
                if !matches!(f, "typed" | "json" | "csv") {
                    return Err(format!("`format` must be typed, json, or csv (got {f})"));
                }
                argv.push(format!("--format={f}"));
            }
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_check_txi" => {
            argv.push("check-txi".into());
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_kit_build" => {
            argv.push("kit-build".into());
            opt(&mut argv, "offset", a.str("offset")?);
            if let Some(rotate) = a.f64("rotate")? {
                argv.push(format!("--rotate={rotate}"));
            }
            opt(&mut argv, "snap", a.str("snap")?);
            opt(&mut argv, "output", a.str("output")?);
            opt(&mut argv, "base-git", a.str("base_git")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            positionals.extend(a.str("kit")?.map(str::to_owned));
        }
        "kq_kit_export" => {
            argv.push("kit-export".into());
            for key in ["module", "area", "output"] {
                opt(&mut argv, key, a.str(key)?);
            }
            flag(&mut argv, "connected", a.bool("connected")?);
            flag(&mut argv, "preserve-tpc", a.bool("preserve_tpc")?);
            flag(&mut argv, "prune-vis", a.bool("prune_vis")?);
            flag(
                &mut argv,
                "allow-missing-models",
                a.bool("allow_missing_models")?,
            );
            flag(
                &mut argv,
                "allow-missing-assets",
                a.bool("allow_missing_assets")?,
            );
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
        }
        "kq_gui_resize_batch" => {
            argv.push("gui-resize-batch".into());
            opt(&mut argv, "output", a.str("output")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            for input in a.strs("inputs")? {
                opt(&mut argv, "input", Some(input));
            }
            for resolution in a.strs("resolutions")? {
                opt(&mut argv, "resolution", Some(resolution));
            }
        }
        "kq_gui_resize" => {
            argv.push("gui-resize".into());
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "output", a.str("output")?);
            for key in ["width", "height"] {
                if let Some(value) = a.uint(key)? {
                    argv.push(format!("--{key}={value}"));
                }
            }
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_txi_set" => {
            argv.push("txi-set".into());
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "output", a.str("output")?);
            flag(&mut argv, "embedded", a.bool("embedded")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            for key in ["target", "directive", "value"] {
                positionals.extend(a.str(key)?.map(str::to_string));
            }
        }
        "kq_dialogue_build" => {
            argv.extend(["dialogue".into(), "build".into()]);
            write_flags(&mut argv, &a)?;
            let blueprint = args
                .get("blueprint")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`blueprint` must be an object".to_string())?;
            positionals.push(blueprint.to_string());
        }
        "kq_dialogue_graph" => {
            argv.extend(["dialogue".into(), "graph".into()]);
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "camera-area", a.str("camera_area")?);
            opt(&mut argv, "camera-from", a.str("camera_from")?);
            flag(&mut argv, "scripts", a.bool("scripts")?);
            opt(&mut argv, "script-module", a.str("script_module")?);
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_dialogue_twine_export" => {
            argv.extend(["dialogue".into(), "twine-export".into()]);
            opt(&mut argv, "from", a.str("from")?);
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_dialogue_twine_import" => {
            argv.extend(["dialogue".into(), "twine-import".into()]);
            write_flags(&mut argv, &a)?;
            let story = a.str("story")?.ok_or("`story` is required")?;
            if story == "-" {
                return Err("`story` must be a file path for MCP".into());
            }
            positionals.push(story.to_string());
            positionals.extend(a.str("resref")?.map(str::to_string));
        }
        "kq_dialogue_twine_apply" => {
            argv.extend(["dialogue".into(), "twine-apply".into()]);
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.extend(a.str("story")?.map(str::to_string));
        }
        "kq_dialogue_redirect" => {
            argv.extend(["dialogue".into(), "redirect".into()]);
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.extend(a.str("link")?.map(str::to_string));
            positionals.extend(a.uint("index")?.map(|index| index.to_string()));
        }
        "kq_save_metadata" | "kq_save_globals" | "kq_save_party" | "kq_save_inventory"
        | "kq_save_journal" => {
            let action = match name {
                "kq_save_metadata" => "metadata",
                "kq_save_globals" => "globals",
                "kq_save_party" => "party",
                "kq_save_journal" => "journal",
                _ => "inventory",
            };
            argv.extend(["save".into(), action.into()]);
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_save_rename" => {
            argv.extend(["save".into(), "rename".into()]);
            flag(
                &mut argv,
                "preserve-gff-layout",
                a.bool("preserve_gff_layout")?,
            );
            write_flags(&mut argv, &a)?;
            for key in ["target", "title"] {
                positionals.extend(a.str(key)?.map(str::to_string));
            }
        }
        "kq_save_set_global" | "kq_save_set_party" => {
            let global = name == "kq_save_set_global";
            let action = if global { "set-global" } else { "set-party" };
            argv.extend(["save".into(), action.into()]);
            flag(
                &mut argv,
                "preserve-gff-layout",
                a.bool("preserve_gff_layout")?,
            );
            write_flags(&mut argv, &a)?;
            if let Some(slot) = a.uint("npc_slot")? {
                argv.push(format!("--npc-slot={slot}"));
            }
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.extend(
                a.str(if global { "name" } else { "field" })?
                    .map(str::to_string),
            );
            positionals.extend(args.get("value").map(Value::to_string));
        }
        "kq_save_set_journal_state" => {
            argv.extend(["save".into(), "set-journal-state".into()]);
            flag(
                &mut argv,
                "preserve-gff-layout",
                a.bool("preserve_gff_layout")?,
            );
            write_flags(&mut argv, &a)?;
            for key in ["target", "plot_id"] {
                positionals.extend(a.str(key)?.map(str::to_string));
            }
            let state = args
                .get("state")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
                .ok_or_else(|| "`state` must be a signed 32-bit integer".to_string())?;
            positionals.push(state.to_string());
        }
        "kq_save_set_inventory" => {
            argv.extend(["save".into(), "set-inventory".into()]);
            flag(
                &mut argv,
                "preserve-gff-layout",
                a.bool("preserve_gff_layout")?,
            );
            write_flags(&mut argv, &a)?;
            for key in ["target", "item", "field"] {
                positionals.extend(a.str(key)?.map(str::to_string));
            }
            positionals.extend(a.uint("value")?.map(|value| value.to_string()));
        }
        "kq_mod_install" => {
            argv.extend(["mod".into(), "install".into()]);
            if let Some(namespace) = a.uint("namespace")? {
                argv.push(format!("--namespace={namespace}"));
            }
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(a.str("package")?.map(str::to_string));
        }
        "kq_reconstruct" => {
            argv.push("reconstruct".into());
            opt(&mut argv, "game", a.str("game")?);
            for dir in a.strs("include_dir")? {
                opt(&mut argv, "include-dir", Some(dir));
            }
            opt(&mut argv, "authoritative-ncs", a.str("authoritative_ncs")?);
            opt(&mut argv, "candidate", a.str("candidate")?);
            for key in ["limit", "check_idempotency"] {
                if let Some(n) = a.uint(key)? {
                    argv.push(format!("--{}={n}", key.replace('_', "-")));
                }
            }
            for key in [
                "no_includes",
                "no_identifiers",
                "no_constants",
                "no_syntax",
                "diff",
            ] {
                flag(&mut argv, &key.replace('_', "-"), a.bool(key)?);
            }
            positionals.extend(a.str("target")?.map(str::to_owned));
        }
        "kq_nss_families" => {
            argv.push("nss-families".into());
            positionals.extend(a.str("modules")?.map(str::to_string));
        }
        "kq_recover_nss" => {
            argv.push("recover-nss".into());
            flag(
                &mut argv,
                "emit-treasure-include",
                a.bool("emit_treasure_include")?,
            );
            flag(
                &mut argv,
                "emit-creature-include",
                a.bool("emit_creature_include")?,
            );
            flag(
                &mut argv,
                "emit-spells-include",
                a.bool("emit_spells_include")?,
            );
            for key in [
                "game",
                "reference",
                "includes",
                "nwscript",
                "profile",
                "counterpart",
            ] {
                opt(&mut argv, key, a.str(key)?);
            }
            positionals.extend(a.str("source")?.map(str::to_string));
        }
        "kq_compile" => {
            argv.push("compile".into());
            opt(&mut argv, "game", a.str("game")?);
            opt(&mut argv, "output", a.str("output")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_sound_convert" => {
            argv.push("sound-convert".into());
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "format", a.str("format")?);
            opt(&mut argv, "output", a.str("output")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_generate_patch" => {
            argv.push("generate-patch".into());
            let module = a.str("module")?;
            let modules = a.strs("modules")?;
            if module.is_some() && !modules.is_empty() {
                return Err("pass either module or modules".into());
            }
            opt(&mut argv, "module", module);
            for name in modules {
                opt(&mut argv, "module", Some(name));
            }
            flag(&mut argv, "scan", a.bool("scan")?);
            opt(&mut argv, "output", a.str("output")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            for resource in a.strs("resources")? {
                opt(&mut argv, "resource", Some(resource));
            }
            positionals.extend(a.str("base")?.map(str::to_string));
            positionals.extend(a.str("modified")?.map(str::to_string));
        }
        "kq_set" => {
            argv.push("set".into());
            opt(&mut argv, "type", a.str("type")?);
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.extend(a.str("path")?.map(str::to_string));
            positionals.extend(a.str("value")?.map(str::to_string));
        }
        "kq_unset" => {
            argv.push("unset".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.extend(a.str("path")?.map(str::to_string));
        }
        "kq_add" => {
            argv.push("add".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.extend(a.str("path")?.map(str::to_string));
            positionals.extend(a.str("json")?.map(str::to_string));
        }
        "kq_journal_show" => {
            argv.extend(["journal".into(), "show".into()]);
            opt(&mut argv, "from", a.str("from")?);
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_journal_set_end" => {
            argv.extend(["journal".into(), "set-end".into()]);
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.extend(a.str("quest")?.map(str::to_string));
            positionals.extend(a.uint("entry")?.map(|id| id.to_string()));
            positionals.extend(a.str("state")?.map(str::to_string));
        }
        "kq_scene_list" => {
            argv.extend(["scene".into(), "list".into()]);
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "kind", a.str("kind")?);
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_scene_transform" => {
            argv.extend(["scene".into(), "transform".into()]);
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "kind", a.str("kind")?);
            if let Some(index) = a.uint("index")? {
                argv.push(format!("--index={index}"));
            }
            for (key, len) in [
                ("position", 3usize),
                ("translate", 3usize),
                ("orientation", 4usize),
            ] {
                if let Some(val) = args.get(key).filter(|v| !v.is_null()) {
                    let arr = val
                        .as_array()
                        .filter(|items| items.len() == len)
                        .ok_or_else(|| {
                            format!("`{key}` must be an array of {len} finite numbers")
                        })?;
                    let mut nums = Vec::with_capacity(len);
                    for item in arr {
                        let n = item.as_f64().filter(|n| n.is_finite()).ok_or_else(|| {
                            format!("`{key}` must be an array of {len} finite numbers")
                        })?;
                        nums.push(n.to_string());
                    }
                    argv.push(format!("--{key}={}", nums.join(",")));
                }
            }
            if let Some(val) = args.get("bearing").filter(|v| !v.is_null()) {
                let n = val
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| "`bearing` must be a finite number".to_string())?;
                argv.push(format!("--bearing={n}"));
            }
            write_flags(&mut argv, &a)?;
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_scene_remove" => {
            argv.extend(["scene".into(), "remove".into()]);
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "kind", a.str("kind")?);
            if let Some(index) = a.uint("index")? {
                argv.push(format!("--index={index}"));
            }
            write_flags(&mut argv, &a)?;
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_faction_show" => {
            argv.extend(["faction".into(), "show".into()]);
            positionals.extend(a.str("target")?.map(str::to_owned));
        }
        "kq_faction_set_reputation" => {
            argv.extend(["faction".into(), "set-reputation".into()]);
            write_flags(&mut argv, &a)?;
            for key in ["target", "observer", "subject"] {
                positionals.extend(a.str(key)?.map(str::to_owned));
            }
            let value = args
                .get("value")
                .and_then(Value::as_u64)
                .filter(|value| *value <= 100)
                .ok_or_else(|| "`value` must be an integer between 0 and 100".to_string())?;
            positionals.push(value.to_string());
        }
        "kq_area_lighting_set" => {
            argv.push("area-lighting-set".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let lighting = args
                .get("lighting")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`lighting` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.push(lighting.to_string());
        }
        "kq_area_audio_set" => {
            argv.push("area-audio-set".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let audio = args
                .get("audio")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`audio` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.push(audio.to_string());
        }
        "kq_area_map_set" => {
            argv.push("area-map-set".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let calibration = args
                .get("calibration")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`calibration` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.push(calibration.to_string());
        }
        "kq_waypoint_add" => {
            argv.push("waypoint-add".into());
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "blueprint", a.str("blueprint")?);
            write_flags(&mut argv, &a)?;
            let waypoint = args
                .get("waypoint")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`waypoint` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.push(waypoint.to_string());
        }
        "kq_camera_add" => {
            argv.push("camera-add".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let camera = args
                .get("camera")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`camera` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.push(camera.to_string());
        }
        "kq_trigger_build" => {
            argv.push("trigger-build".into());
            write_flags(&mut argv, &a)?;
            let blueprint = args
                .get("blueprint")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`blueprint` must be an object".to_string())?;
            positionals.push(blueprint.to_string());
        }
        "kq_placeable_build" | "kq_door_build" | "kq_item_build" | "kq_store_build"
        | "kq_creature_build" | "kq_encounter_build" | "kq_sound_build" | "kq_waypoint_build" => {
            argv.push(name.trim_start_matches("kq_").replace('_', "-"));
            write_flags(&mut argv, &a)?;
            let blueprint = args
                .get("blueprint")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`blueprint` must be an object".to_string())?;
            positionals.push(blueprint.to_string());
        }
        "kq_sound_add" => {
            argv.push("sound-add".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let sound = args
                .get("sound")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`sound` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.push(sound.to_string());
        }
        "kq_door_add" => {
            argv.push("door-add".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let door = args
                .get("door")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`door` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.push(door.to_string());
        }
        "kq_encounter_add" => {
            argv.push("encounter-add".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let placement = args
                .get("encounter")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`encounter` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_owned));
            positionals.push(placement.to_string());
        }
        "kq_creature_add" => {
            argv.push("creature-add".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let placement = args
                .get("creature")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`creature` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_owned));
            positionals.push(placement.to_string());
        }
        "kq_store_add" => {
            argv.push("store-add".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let placement = args
                .get("store")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`store` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_owned));
            positionals.push(placement.to_string());
        }
        "kq_placeable_add" => {
            argv.push("placeable-add".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let placeable = args
                .get("placeable")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`placeable` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.push(placeable.to_string());
        }
        "kq_area_build" => {
            argv.push("area-build".into());
            write_flags(&mut argv, &a)?;
            let input_arg = match (a.str("input")?, args.get("spec")) {
                (Some(path), None) => path.to_string(),
                (None, Some(spec)) if spec.is_object() => spec.to_string(),
                (Some(_), Some(_)) => {
                    return Err("pass either `input` or `spec`, not both".into());
                }
                (None, Some(_)) => return Err("`spec` must be an object".into()),
                (None, None) => return Err("missing required `input` or `spec`".into()),
            };
            positionals.push(input_arg);
        }
        "kq_module_build" => {
            argv.push("module-build".into());
            write_flags(&mut argv, &a)?;
            let input_arg = match (a.str("input")?, args.get("spec")) {
                (Some(path), None) => path.to_string(),
                (None, Some(spec)) if spec.is_object() => spec.to_string(),
                (Some(_), Some(_)) => {
                    return Err("pass either `input` or `spec`, not both".into());
                }
                (None, Some(_)) => return Err("`spec` must be an object".into()),
                (None, None) => return Err("missing required `input` or `spec`".into()),
            };
            positionals.push(input_arg);
        }
        "kq_module_entry" => {
            argv.push("module-entry".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let entry = args
                .get("entry")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`entry` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.push(entry.to_string());
        }
        "kq_layout_build" => {
            argv.push("layout-build".into());
            write_flags(&mut argv, &a)?;
            let source = args
                .get("source")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`source` must be an object".to_string())?;
            positionals.push(source.to_string());
        }
        "kq_key_pack" => {
            argv.push("key-pack".into());
            opt(&mut argv, "input", a.str("input")?);
            opt(&mut argv, "output", a.str("output")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
        }
        "kq_trigger_add" => {
            argv.push("trigger-add".into());
            opt(&mut argv, "from", a.str("from")?);
            write_flags(&mut argv, &a)?;
            let trigger = args
                .get("trigger")
                .filter(|value| value.is_object())
                .ok_or_else(|| "`trigger` must be an object".to_string())?;
            positionals.extend(a.str("target")?.map(str::to_string));
            positionals.push(trigger.to_string());
        }
        "kq_init_game" => {
            argv.push("init-game".into());
            let game = a.str("game")?;
            if !matches!(game, Some("k1" | "k2")) {
                return Err("`game` must be k1 or k2".into());
            }
            opt(&mut argv, "game", game);
            opt(&mut argv, "output", a.str("output")?);
            opt(&mut argv, "layout", a.str("layout")?);
            flag(&mut argv, "menu", a.bool("menu")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
        }
        "kq_model_build" => {
            argv.push("model-build".into());
            let game = a.str("game")?;
            if !matches!(game, Some("k1" | "k2")) {
                return Err("`game` must be k1 or k2".into());
            }
            opt(&mut argv, "game", game);
            opt(&mut argv, "input", a.str("input")?);
            opt(&mut argv, "input-format", a.str("input_format")?);
            opt(&mut argv, "supermodel", a.str("supermodel")?);
            opt(&mut argv, "output", a.str("output")?);
            flag(&mut argv, "preserve-bounds", a.bool("preserve_bounds")?);
            flag(
                &mut argv,
                "preserve-mesh-statistics",
                a.bool("preserve_mesh_statistics")?,
            );
            flag(
                &mut argv,
                "preserve-ascii-statistics",
                a.bool("preserve_ascii_statistics")?,
            );
            opt(
                &mut argv,
                "controller-metadata-from",
                a.str("controller_metadata_from")?,
            );
            opt(
                &mut argv,
                "node-numbering-from",
                a.str("node_numbering_from")?,
            );
            opt(
                &mut argv,
                "controller-layout-from",
                a.str("controller_layout_from")?,
            );
            opt(&mut argv, "mdx-layout-from", a.str("mdx_layout_from")?);
            opt(
                &mut argv,
                "face-metadata-from",
                a.str("face_metadata_from")?,
            );
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
        }
        "kq_layout_position_set" => {
            argv.push("layout-position-set".into());
            for key in ["from", "output", "to", "section"] {
                opt(&mut argv, key, a.str(key)?);
            }
            if let Some(index) = a.uint("index")? {
                argv.push(format!("--index={index}"));
            }
            let position = args
                .get("position")
                .and_then(Value::as_array)
                .filter(|position| position.len() == 3)
                .ok_or_else(|| "`position` must be an array of three numbers".to_string())?;
            let values = position
                .iter()
                .map(|value| {
                    value
                        .as_f64()
                        .map(|coordinate| coordinate.to_string())
                        .ok_or_else(|| "`position` must be an array of three numbers".to_string())
                })
                .collect::<Result<Vec<_>, _>>()?;
            argv.push(format!("--position={}", values.join(",")));
            flag(&mut argv, "compatible", a.bool("compatible")?);
            flag(&mut argv, "preserve-source", a.bool("preserve_source")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_model_header_set" => {
            argv.push("model-header-set".into());
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "output", a.str("output")?);
            opt(&mut argv, "to", a.str("to")?);
            if let Some(value) = args.get("affected_by_fog").filter(|value| !value.is_null()) {
                let value = value
                    .as_bool()
                    .ok_or_else(|| "`affected_by_fog` must be a boolean".to_string())?;
                argv.push(format!("--affected-by-fog={value}"));
            }
            if let Some(value) = args.get("animation_scale").filter(|value| !value.is_null()) {
                let value = value
                    .as_f64()
                    .ok_or_else(|| "`animation_scale` must be a number".to_string())?;
                argv.push(format!("--animation-scale={value}"));
            }
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(a.str("target")?.map(str::to_string));
        }
        "kq_model_material_set" => {
            argv.push("model-material-set".into());
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "output", a.str("output")?);
            opt(&mut argv, "to", a.str("to")?);
            opt(&mut argv, "slot", a.str("slot")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            for key in ["target", "old", "new"] {
                positionals.extend(a.str(key)?.map(str::to_string));
            }
        }
        "kq_path_build" => {
            argv.push("path-build".into());
            let file = a.str("file")?;
            if file == Some("-") {
                return Err("`file` must be a JSON file path".into());
            }
            opt(&mut argv, "output", a.str("output")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(file.map(str::to_string));
        }
        "kq_walkmesh_build" => {
            argv.push("walkmesh-build".into());
            let file = a.str("file")?;
            if file == Some("-") {
                return Err("`file` must be a file path".into());
            }
            let input_format = a.str("input_format")?;
            if let Some(format) = input_format {
                if !matches!(format, "json" | "ascii" | "obj" | "gltf" | "glb") {
                    return Err(format!(
                        "`input_format` must be json, ascii, obj, gltf, or glb (got {format})"
                    ));
                }
            }
            opt(&mut argv, "input-format", input_format);
            let door_state = a.str("door_state")?;
            if let Some(state) = door_state {
                if !matches!(state, "closed" | "open1" | "open2") {
                    return Err(format!(
                        "door_state must be closed, open1, or open2 (got {state})"
                    ));
                }
            }
            opt(&mut argv, "door-state", door_state);
            opt(&mut argv, "output", a.str("output")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(file.map(str::to_string));
        }
        "kq_cubemap_build" => {
            argv.push("cubemap-build".into());
            opt(&mut argv, "sheet", a.str("sheet")?);
            opt(&mut argv, "compression", a.str("compression")?);
            texture_build_options(&mut argv, &a)?;
            positionals.extend(a.strs("faces")?.into_iter().map(str::to_string));
        }
        "kq_flipbook_build" => {
            argv.push("flipbook-build".into());
            for key in ["columns", "rows"] {
                if let Some(value) = a.uint(key)? {
                    argv.push(format!("--{key}={value}"));
                }
            }
            if let Some(value) = args.get("fps").filter(|value| !value.is_null()) {
                let value = value
                    .as_f64()
                    .ok_or_else(|| "`fps` must be a number".to_string())?;
                argv.push(format!("--fps={value}"));
            }
            opt(&mut argv, "sheet", a.str("sheet")?);
            opt(&mut argv, "compression", a.str("compression")?);
            texture_build_options(&mut argv, &a)?;
            flag(&mut argv, "trim-mip-tail", a.bool("trim_mip_tail")?);
            positionals.extend(a.strs("frames")?.into_iter().map(str::to_string));
        }
        "kq_texture_convert" => {
            argv.push("texture-convert".into());
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "to", a.str("to")?);
            opt(&mut argv, "output", a.str("output")?);
            opt(&mut argv, "txi", a.str("txi")?);
            if let Some(level) = a.uint("level")? {
                argv.push(format!("--level={level}"));
            }
            if let Some(face) = a.uint("face")? {
                argv.push(format!("--face={face}"));
            }
            if let Some(frame) = a.uint("frame")? {
                argv.push(format!("--frame={frame}"));
            }
            flag(&mut argv, "compatible", a.bool("compatible")?);
            flag(&mut argv, "sheet", a.bool("sheet")?);
            flag(&mut argv, "cube-strip", a.bool("cube_strip")?);
            opt(&mut argv, "compression", a.str("compression")?);
            flag(&mut argv, "mipmaps", a.bool("mipmaps")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(a.str("input")?.map(str::to_string));
        }
        "kq_ltr_edit" => {
            argv.push("ltr-edit".into());
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "output", a.str("output")?);
            opt(&mut argv, "to", a.str("to")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            let edits = args
                .get("edits")
                .filter(|value| value.is_array())
                .ok_or_else(|| "`edits` must be an array".to_string())?;
            positionals.extend(a.str("input")?.map(str::to_string));
            positionals.push(edits.to_string());
        }
        "kq_new" => {
            argv.push("new".into());
            opt(&mut argv, "from", a.str("from")?);
            opt(&mut argv, "file-type", a.str("file_type")?);
            opt(&mut argv, "columns", a.str("columns")?);
            opt(&mut argv, "to", a.str("to")?);
            opt(&mut argv, "output", a.str("output")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(a.str("type")?.map(str::to_string));
            positionals.extend(a.str("resref")?.map(str::to_string));
        }
        "kq_import" => {
            argv.push("import".into());
            flag(&mut argv, "validate-timeline", a.bool("validate_timeline")?);
            opt(&mut argv, "as", a.str("as")?);
            if let Some(f) = a.str("format")? {
                if !matches!(f, "auto" | "typed" | "csv" | "native") {
                    return Err(format!(
                        "`format` must be auto, typed, csv, or native (got {f})"
                    ));
                }
                argv.push(format!("--format={f}"));
            }
            write_flags(&mut argv, &a)?;
            positionals.extend(a.str("file")?.map(str::to_string));
        }
        "kq_pack" => {
            argv.push("pack".into());
            opt(&mut argv, "output", a.str("output")?);
            opt(&mut argv, "kind", a.str("kind")?);
            flag(&mut argv, "preserve-names", a.bool("preserve_names")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(a.str("dir")?.map(str::to_string));
        }
        "kq_unpack" => {
            argv.push("unpack".into());
            opt(&mut argv, "output", a.str("output")?);
            opt(&mut argv, "key-file", a.str("key_file")?);
            opt(&mut argv, "filter", a.str("filter")?);
            flag(&mut argv, "preserve-names", a.bool("preserve_names")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            positionals.extend(a.str("archive")?.map(str::to_string));
        }
        "kq_rm" => {
            argv.push("rm".into());
            opt(&mut argv, "from", a.str("from")?);
            flag(&mut argv, "dry-run", a.bool("dry_run")?);
            flag(&mut argv, "no-backup", a.bool("no_backup")?);
            positionals.extend(a.str("resref")?.map(str::to_string));
        }
        _ => return Err(format!("unknown tool: {name}")),
    }

    if !positionals.is_empty() {
        argv.push("--".into());
        argv.extend(positionals);
    }
    Ok(argv)
}

fn write_flags(argv: &mut Vec<String>, a: &ToolArgs) -> Result<(), String> {
    for flag_name in ["to", "output"] {
        if let Some(v) = a.str(flag_name)? {
            argv.push(format!("--{flag_name}={v}"));
        }
    }
    for (arg_name, flag_name) in [
        ("in_place", "in-place"),
        ("dry_run", "dry-run"),
        ("no_backup", "no-backup"),
    ] {
        if a.bool(arg_name)? {
            argv.push(format!("--{flag_name}"));
        }
    }
    Ok(())
}

/// `--type`, `--module`, `--source`, shared by ls/grep/graph.
fn filters(argv: &mut Vec<String>, a: &ToolArgs) -> Result<(), String> {
    for t in a.strs("type")? {
        argv.push(format!("--type={t}"));
    }
    for m in a.strs("module")? {
        argv.push(format!("--module={m}"));
    }
    if let Some(s) = a.str("source")? {
        if !SOURCE_KINDS.contains(&s) {
            return Err(format!(
                "`source` must be one of {}",
                SOURCE_KINDS.join(", ")
            ));
        }
        argv.push(format!("--source={s}"));
    }
    Ok(())
}

/// `tools/call`. An `Err` is a protocol error (unknown tool, malformed
/// params). Bad arguments and failed runs come back as a tool result with
/// `isError: true`, so the model sees the message and can correct itself.
fn call_tool(
    params: &Value,
    defaults: &Defaults,
    exec: &dyn Fn(&[String]) -> Result<Run>,
) -> Result<Value, String> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or("tools/call needs a `name`")?;
    if !tool_definitions().iter().any(|t| t["name"] == name) {
        return Err(format!("unknown tool: {name}"));
    }
    if !defaults.writes && is_write_tool(name) {
        return Ok(tool_result(
            format!(
                "tool `{name}` is disabled in read-only mode (omit `--read-only`, or pass `--allow-writes` on `--http`)"
            ),
            true,
        ));
    }
    let empty = Map::new();
    let args = match params.get("arguments") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(m)) => m,
        Some(_) => return Err("`arguments` must be an object".into()),
    };

    let argv = match build_argv(name, args, defaults) {
        Ok(argv) => argv,
        Err(message) => return Ok(tool_result(message, true)),
    };
    let run = match exec(&argv) {
        Ok(run) => run,
        Err(e) => return Ok(tool_result(format!("could not run kq: {e:#}"), true)),
    };
    if matches!(name, "kq_delta" | "kq_module_diff" | "kq_install_diff")
        && matches!(run.code, exit::OK | exit::DIFFER)
        && run.stdout.is_empty()
    {
        let status = json!({"different":run.code==exit::DIFFER,"exit_code":run.code});
        return Ok(tool_result_with_structured(
            status.to_string(),
            false,
            Some(status),
        ));
    }
    if name == "kq_reconstruct" && run.code != exit::OK {
        if let Ok(json) = serde_json::from_str::<Value>(&run.stdout) {
            return Ok(tool_result_with_structured(
                truncate(run.stdout),
                run.code != exit::NO_MATCH,
                Some(json),
            ));
        }
    }
    if run.code == exit::OK
        && name == "kq_cat"
        && matches!(
            args.get("format").and_then(Value::as_str),
            Some("mdl-ascii" | "mdl-ascii-pykotor" | "walkmesh-ascii")
        )
    {
        let preview = truncate(run.stdout.clone());
        return Ok(tool_result_with_structured(
            preview,
            false,
            Some(json!({"ascii": run.stdout})),
        ));
    }
    if run.code == exit::OK
        && name == "kq_cat"
        && args.get("format").and_then(Value::as_str) == Some("obj")
    {
        let preview = truncate(run.stdout.clone());
        return Ok(tool_result_with_structured(
            preview,
            false,
            Some(json!({"obj": run.stdout})),
        ));
    }
    if run.code == exit::OK
        && name == "kq_cat"
        && args.get("format").and_then(Value::as_str) == Some("gltf")
    {
        let structured = serde_json::from_str::<Value>(run.stdout.trim()).ok();
        let preview = truncate(run.stdout.clone());
        return Ok(tool_result_with_structured(preview, false, structured));
    }
    if run.code == exit::OK
        && name == "kq_cat"
        && args.get("format").and_then(Value::as_str) == Some("glb")
    {
        let glb_b64 = run.stdout.trim().to_string();
        return Ok(tool_result_with_structured(
            truncate(glb_b64.clone()),
            false,
            Some(json!({"glb_base64": glb_b64})),
        ));
    }
    if name == "kq_recover_nss" && run.code == exit::DIFFER {
        return Ok(tool_result(run.stderr.trim().to_owned(), true));
    }
    Ok(interpret(run))
}

/// Map a child run onto a tool result, keyed off kq's stable exit codes.
pub fn interpret(run: Run) -> Value {
    let stderr = run.stderr.trim();
    match run.code {
        exit::OK | exit::DIFFER => {
            let trimmed = run.stdout.trim();
            let structured = serde_json::from_str::<Value>(trimmed).ok().map(|v| {
                if v.is_object() {
                    v
                } else {
                    json!({ "result": v })
                }
            });
            tool_result_with_structured(truncate(run.stdout), false, structured)
        }
        exit::NO_MATCH => tool_result("No matches.".into(), false),
        exit::NO_INSTALL => tool_result(
            format!(
                "{stderr}\nNo KotOR install resolved. Pass `install` with the game folder \
(the one containing chitin.key), or start the server with `kq mcp -i PATH` / KQ_INSTALL."
            ),
            true,
        ),
        code => {
            let mut text = format!("kq exited with code {code}");
            if !stderr.is_empty() {
                text.push_str(":\n");
                text.push_str(stderr);
            }
            tool_result(text, true)
        }
    }
}

fn tool_result(text: String, is_error: bool) -> Value {
    tool_result_with_structured(text, is_error, None)
}

fn tool_result_with_structured(text: String, is_error: bool, structured: Option<Value>) -> Value {
    let mut obj = Map::new();
    obj.insert("content".into(), json!([{ "type": "text", "text": text }]));
    if let Some(sc) = structured {
        obj.insert("structuredContent".into(), sc);
    }
    obj.insert("isError".into(), json!(is_error));
    Value::Object(obj)
}

fn truncate(mut text: String) -> String {
    if text.len() <= MAX_OUTPUT_BYTES {
        return text;
    }
    let mut cut = MAX_OUTPUT_BYTES;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let total = text.len();
    text.truncate(cut);
    text.push_str(&format!(
        "\n[output truncated at {cut} of {total} bytes; narrow with limit, type, module, or a more specific name]"
    ));
    text
}

pub(crate) fn run_kq_exe(exe: &std::path::Path, argv: &[String]) -> Result<Run> {
    run_kq(exe, argv)
}

/// Run this binary with `argv`, with a timeout. stdout and stderr are drained
/// on their own threads so a large result cannot deadlock on a full pipe.
fn run_kq(exe: &std::path::Path, argv: &[String]) -> Result<Run> {
    let mut command = Command::new(exe);
    command.args(argv);
    run_process(command, CALL_TIMEOUT)
}

pub(crate) fn run_process(mut command: Command, timeout: Duration) -> Result<Run> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut out_pipe = child.stdout.take().expect("piped stdout");
    let mut err_pipe = child.stderr.take().expect("piped stderr");
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out_pipe.read_to_end(&mut buf);
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = err_pipe.read_to_end(&mut buf);
        buf
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stdout = String::from_utf8_lossy(&out_thread.join().unwrap_or_default()).into_owned();
    let stderr = String::from_utf8_lossy(&err_thread.join().unwrap_or_default()).into_owned();
    match status {
        Some(s) => Ok(Run {
            code: s.code().unwrap_or(exit::FAILURE),
            stdout,
            stderr,
        }),
        None => anyhow::bail!("timed out after {}s", timeout.as_secs()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    fn no_exec(_: &[String]) -> Result<Run> {
        panic!("should not run kq")
    }

    #[test]
    fn initialize_echoes_a_supported_version() {
        let r = handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#,
            &Defaults::default(),
            &no_exec,
        )
        .unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(r["result"]["serverInfo"]["name"], "kq");
        assert!(r["result"]["capabilities"]["tools"].is_object());
    }

    #[test]
    fn initialize_falls_back_to_newest_for_unknown_version() {
        let r = handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
            &Defaults::default(),
            &no_exec,
        )
        .unwrap();
        assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
    }

    #[test]
    fn notifications_get_no_reply() {
        let r = handle_line(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            &Defaults::default(),
            &no_exec,
        );
        assert!(r.is_none());
    }

    #[test]
    fn unknown_method_and_bad_json_are_protocol_errors() {
        let d = Defaults::default();
        let r = handle_line(r#"{"jsonrpc":"2.0","id":7,"method":"nope"}"#, &d, &no_exec).unwrap();
        assert_eq!(r["error"]["code"], METHOD_NOT_FOUND);
        assert_eq!(r["id"], 7);
        let r = handle_line("{not json", &d, &no_exec).unwrap();
        assert_eq!(r["error"]["code"], PARSE_ERROR);
    }

    #[test]
    fn read_and_write_tool_annotations_and_schemas_are_closed() {
        let write_names = [
            "kq_kit_build",
            "kq_kit_export",
            "kq_gui_resize_batch",
            "kq_gui_resize",
            "kq_txi_set",
            "kq_dialogue_build",
            "kq_dialogue_twine_apply",
            "kq_dialogue_twine_import",
            "kq_compile",
            "kq_dialogue_redirect",
            "kq_mod_install",
            "kq_set",
            "kq_unset",
            "kq_add",
            "kq_new",
            "kq_init_game",
            "kq_install_layout",
            "kq_journal_set_end",
            "kq_scene_transform",
            "kq_scene_remove",
            "kq_faction_set_reputation",
            "kq_area_lighting_set",
            "kq_area_audio_set",
            "kq_area_map_set",
            "kq_waypoint_build",
            "kq_waypoint_add",
            "kq_camera_add",
            "kq_placeable_add",
            "kq_door_add",
            "kq_sound_add",
            "kq_sound_build",
            "kq_trigger_build",
            "kq_placeable_build",
            "kq_door_build",
            "kq_item_build",
            "kq_encounter_build",
            "kq_encounter_add",
            "kq_creature_build",
            "kq_creature_add",
            "kq_store_build",
            "kq_store_add",
            "kq_area_build",
            "kq_module_build",
            "kq_module_entry",
            "kq_key_pack",
            "kq_trigger_add",
            "kq_layout_build",
            "kq_ltr_edit",
            "kq_path_build",
            "kq_model_build",
            "kq_layout_position_set",
            "kq_model_header_set",
            "kq_model_material_set",
            "kq_walkmesh_build",
            "kq_texture_convert",
            "kq_flipbook_build",
            "kq_cubemap_build",
            "kq_import",
            "kq_pack",
            "kq_unpack",
            "kq_rm",
            "kq_sound_convert",
            "kq_save_rename",
            "kq_save_set_global",
            "kq_save_set_party",
            "kq_save_set_inventory",
            "kq_save_set_journal_state",
            "kq_generate_patch",
        ];
        let tools = tool_definitions();
        assert_eq!(
            tools.len(),
            tool_definitions_for(false).len() + write_names.len()
        );
        let mut names = std::collections::HashSet::new();
        for t in &tools {
            let name = t["name"].as_str().unwrap();
            assert!(names.insert(name), "duplicate tool {name}");
            if write_names.contains(&name) {
                assert_eq!(t["annotations"]["readOnlyHint"], false, "{name}");
                assert_eq!(t["annotations"]["destructiveHint"], true, "{name}");
                assert!(
                    t["description"]
                        .as_str()
                        .unwrap()
                        .ends_with("pass dry_run first to preview."),
                    "{name} missing safety suffix"
                );
            } else {
                assert_eq!(t["annotations"]["readOnlyHint"], true, "{name}");
                assert_eq!(t["annotations"]["destructiveHint"], false, "{name}");
                assert_eq!(t["annotations"]["idempotentHint"], true, "{name}");
            }
            assert_eq!(t["inputSchema"]["additionalProperties"], false, "{name}");
            assert_eq!(
                t["inputSchema"]["properties"]["install"].is_object(),
                !matches!(
                    name,
                    "kq_init_game"
                        | "kq_kit_build"
                        | "kq_generate_patch"
                        | "kq_key_pack"
                        | "kq_layout_build"
                        | "kq_area_build"
                        | "kq_module_build"
                        | "kq_path_build"
                        | "kq_model_build"
                        | "kq_walkmesh_build"
                        | "kq_save_metadata"
                        | "kq_save_rename"
                        | "kq_save_globals"
                        | "kq_save_set_global"
                        | "kq_save_party"
                        | "kq_save_set_party"
                        | "kq_save_inventory"
                        | "kq_save_set_inventory"
                        | "kq_save_journal"
                        | "kq_save_set_journal_state"
                )
            );
        }
        for name in write_names {
            assert!(names.contains(name), "missing write tool {name}");
        }
    }

    #[test]
    fn read_only_mode_hides_and_blocks_write_tools() {
        let ro_tools = tool_definitions_for(false);
        assert!(ro_tools.iter().any(|t| t["name"] == "kq_layout_check"));
        assert!(ro_tools.iter().any(|t| t["name"] == "kq_journal_show"));
        assert!(!ro_tools.iter().any(|t| t["name"] == "kq_journal_set_end"));
        assert!(ro_tools.iter().any(|t| t["name"] == "kq_scene_list"));
        assert!(!ro_tools.iter().any(|t| t["name"] == "kq_scene_transform"));
        assert!(!ro_tools.iter().any(|t| t["name"] == "kq_scene_remove"));
        assert!(ro_tools.iter().any(|t| t["name"] == "kq_save_inventory"));
        assert!(!ro_tools
            .iter()
            .any(|t| t["name"] == "kq_save_set_inventory"));
        assert!(ro_tools.iter().any(|t| t["name"] == "kq_save_party"));
        assert!(!ro_tools.iter().any(|t| t["name"] == "kq_save_set_party"));
        assert!(ro_tools.iter().any(|t| t["name"] == "kq_save_globals"));
        assert!(!ro_tools.iter().any(|t| t["name"] == "kq_save_set_global"));
        assert!(!ro_tools.iter().any(|t| t["name"] == "kq_set"));
        assert!(!ro_tools.iter().any(|t| t["name"] == "kq_walkmesh_build"));
        assert!(ro_tools.iter().any(|t| t["name"] == "kq_get"));
        assert!(ro_tools.iter().any(|t| t["name"] == "kq_export"));
        assert!(ro_tools
            .iter()
            .any(|t| t["name"] == "kq_dialogue_twine_export"));

        let ro_defaults = Defaults {
            writes: false,
            ..Default::default()
        };
        let list_reply = handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
            &ro_defaults,
            &no_exec,
        )
        .unwrap();
        assert_eq!(list_reply["result"]["tools"], json!(ro_tools));

        let call_reply = handle_line(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"kq_set","arguments":{"target":"hero.utc","path":"Tag","value":"x"}}}"#,
            &ro_defaults,
            &no_exec,
        )
        .unwrap();
        assert_eq!(call_reply["result"]["isError"], true);
        assert!(call_reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("read-only mode"));
    }

    #[test]
    fn write_tools_build_argv_with_hyphenated_values() {
        let d = Defaults::default();
        let get_argv = build_argv(
            "kq_get",
            &args(json!({"target": "hero.utc", "path": "Tag"})),
            &d,
        )
        .unwrap();
        let dd = get_argv.iter().position(|x| x == "--").unwrap();
        assert_eq!(&get_argv[dd + 1..], ["hero.utc", "Tag"]);

        let set_argv = build_argv(
            "kq_set",
            &args(json!({
                "target": "hero.utc",
                "path": "PlotIndex",
                "value": "-1",
                "dry_run": true
            })),
            &d,
        )
        .unwrap();
        assert!(set_argv.contains(&"--dry-run".to_string()));
        let dd = set_argv.iter().position(|x| x == "--").unwrap();
        assert_eq!(&set_argv[dd + 1..], ["hero.utc", "PlotIndex", "-1"]);
    }

    #[test]
    fn positionals_follow_double_dash() {
        let argv = build_argv(
            "kq_grep",
            &args(json!({"pattern": "-i", "type": ["dlg"]})),
            &Defaults::default(),
        )
        .unwrap();
        let dd = argv.iter().position(|a| a == "--").unwrap();
        assert_eq!(argv[dd + 1], "-i");
        assert!(argv.contains(&"--type=dlg".to_string()));
        assert!(argv.contains(&"--limit=50".to_string()));
    }

    #[test]
    fn default_install_applies_and_can_be_overridden() {
        let d = Defaults {
            install: Some("/game".into()),
            ..Default::default()
        };
        let argv = build_argv("kq_info", &Map::new(), &d).unwrap();
        assert!(argv.contains(&"--install=/game".to_string()));
        let argv = build_argv("kq_info", &args(json!({"install": "/other"})), &d).unwrap();
        assert!(argv.contains(&"--install=/other".to_string()));
        assert!(!argv.contains(&"--install=/game".to_string()));
    }

    #[test]
    fn bad_arguments_become_tool_errors_not_protocol_errors() {
        let d = Defaults::default();
        for bad in [
            r#"{"name":"kq_which","arguments":{}}"#,
            r#"{"name":"kq_ls","arguments":{"bogus":1}}"#,
            r#"{"name":"kq_ls","arguments":{"source":"nowhere"}}"#,
            r#"{"name":"kq_cat","arguments":{"resref":"x","format":"raw"}}"#,
            r#"{"name":"kq_cat","arguments":{}}"#,
        ] {
            let line =
                format!(r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{bad}}}"#);
            let r = handle_line(&line, &d, &no_exec).unwrap();
            assert_eq!(r["result"]["isError"], true, "{bad}");
        }
        let r = handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"kq_nope"}}"#,
            &d,
            &no_exec,
        )
        .unwrap();
        assert_eq!(r["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn exit_codes_map_to_results() {
        let run = |code| Run {
            code,
            stdout: "{}".into(),
            stderr: "boom".into(),
        };
        assert_eq!(interpret(run(0))["isError"], false);
        assert_eq!(
            interpret(run(exit::NO_MATCH))["content"][0]["text"],
            "No matches."
        );
        assert_eq!(interpret(run(exit::DIFFER))["isError"], false);
        assert_eq!(interpret(run(exit::NO_INSTALL))["isError"], true);
        assert_eq!(interpret(run(exit::FAILURE))["isError"], true);
    }

    #[test]
    fn truncation_respects_char_boundaries() {
        let s = "é".repeat(MAX_OUTPUT_BYTES);
        let t = truncate(s);
        assert!(t.contains("[output truncated"));
    }
}
