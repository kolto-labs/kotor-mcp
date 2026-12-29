# Using kq with AI agents

> **Fastest setup:** Use the interactive setup generator at **[kolto-labs.github.io/kotor-mcp](https://kolto-labs.github.io/kotor-mcp/)** to get ready-to-paste configs for Claude, Gemini, ChatGPT, Cursor, or VS Code with your game path already escaped.

kq reaches agents in three layers. Use as many as your tool supports:

1. **MCP server**. `kq mcp` exposes tools for querying, editing, and building resources.
2. **Plugin**: [`plugin/`](../plugin/) bundles the server config with skills and an explorer agent,
   for Claude Code and Cursor.
3. **Repo instructions**: [`AGENTS.md`](../AGENTS.md) is the contract for agents working inside
   this repository. `CLAUDE.md` and `GEMINI.md` import it.

## The MCP server

See the [project and scene workflow](../README.md#project-and-scene-workflow)
for selecting a project, inspecting a module, editing assets and playtesting.

```bash
kq mcp                            # stdio server (reads + writes, KQ_INSTALL or cwd)
kq mcp --read-only -i /path/to/game   # stdio server with write tools disabled
kq mcp -i /path/to/game           # stdio server pinned to an install
kq mcp --http -i /path/to/game    # local Streamable HTTP (read-only unless --allow-writes)
kq mcp --tunnel -i /path/to/game  # 1-command HTTPS Cloudflare Quick Tunnel (read-only unless --allow-writes)
```

The server speaks MCP over stdio and Streamable HTTP (`POST /mcp`, protocol revisions 2024-11-05 through 2025-11-25). Write tools are enabled on local stdio by default (`--read-only` disables them), and disabled over `--http` / `--tunnel` unless `--allow-writes` is passed. Tools that work with an installation accept an optional `install` argument that overrides the server default.

| Tool | CLI equivalent | Mode | Use it to |
|------|----------------|------|-----------|
| `kq_info` | `kq info` | Read | Confirm the target and see what it contains |
| `kq_ls` | `kq ls` | Read | Find resources by name, type, module, or source |
| `kq_which` | `kq which` | Read | See every copy of a ResRef and which one loads |
| `kq_layout_check` | `kq layout-check` | Read | Check an indexed `area` (optionally scoped to a `module`) or an explicit LYT/VIS pair |
| `kq_module_check` | `kq module-check` | Read | Check the IFO entry area's ARE and GIT in indexed `module` resources or in a standalone capsule passed as `install`. Set `all_areas: true` to check every declared area. |
| `kq_cat` | `kq cat` | Read | Read one decoded resource (JSON, gron, or outline) |
| `kq_get` | `kq get` | Read | Read a field, 2DA cell, TLK entry, or SSF slot |
| `kq_export` | `kq export` | Read | Export `kq-typed-1` JSON, decoded JSON, or 2DA CSV |
| `kq_grep` | `kq grep` | Read | Search decoded contents |
| `kq_graph` | `kq graph` | Read | Find used, unused, overshadowed, and missing references |
| `kq_delta` | `kq delta` | Read | Diff two resources, or a copy against what it shadows |
| `kq_set` | `kq set` | Write | Edit a GFF field, 2DA cell, TLK field, or SSF slot |
| `kq_unset` | `kq unset` | Write | Delete a GFF field/item, clear a 2DA/SSF slot, or remove an archive member |
| `kq_add` | `kq add` | Write | Append a GFF list struct, 2DA row, TLK entry, or archive member |
| `kq_key_pack` | `kq key-pack` | Write | Build a fresh KEY/BIF tree from archive directories under `input` |
| `kq_layout_build` | `kq layout-build` | Write | Build native LYT and VIS files from a room layout and directed visibility map |
| `kq_init_game` | `kq init-game` | Write | Create a Sky Study project in a fresh `output` directory for `game` (`k1` or `k2`), with an optional original title screen (`menu`) |
| `kq_trigger_add` | `kq trigger-add` | Write | Place a relative polygon trigger referencing an existing UTT blueprint in an area GIT |
| `kq_waypoint_add` | `kq waypoint-add` | Write | Place a named waypoint in an area GIT with a position, bearing and optional map note |
| `kq_module_entry` | `kq module-entry` | Write | Change an IFO's entry `area`, `position`, or `facing_degrees` using an `entry` object. Select the source with `from` for indexed IFOs |
| `kq_walkmesh_build` | `kq walkmesh-build` | Write | Build a [native area walkmesh](../README.md#kq-walkmesh-build-file--o-roomwok) from a JSON `file` on the server into a `.wok` `output` path |
| `kq_texture_convert` | `kq texture-convert` | Write | Convert loose or indexed TGA, TPC and DDS textures, with separate Microsoft and compact BioWare DDS output |
| `kq_gui_resize` | `kq gui-resize` | Write | Resize a loose or indexed GUI layout to explicit width and height with a dry run |
| `kq_ltr_edit` | `kq ltr-edit` | Write | Edit selected KotOR name probabilities from a loose or indexed LTR with an output path and dry run |
| `kq_txi_set` | `kq txi-set` | Write | Set a scalar or coordinate block in loose or indexed TXI, or edit native TPC metadata with `embedded: true` |
| `kq_path_build` | `kq path-build` | Write | Build a native PTH from ordered navigation points and directed edges |
| `kq_model_build` | `kq model-build` | Write | Build matching static PC Odyssey MDL and MDX resources with optional lightmap coordinates |
| `kq_new` | `kq new` | Write | Create a blank or cloned GFF, 2DA, TLK, SSF, or archive |
| `kq_import` | `kq import` | Write | Import `kq-typed-1` JSON, 2DA CSV, or native bytes into native format |
| `kq_pack` | `kq pack` | Write | Pack a directory into an archive. An optional `kind` overrides the output extension |
| `kq_unpack` | `kq unpack` | Write | Extract resources from a KEY/BIF index or a standalone archive. Pass `key_file` to name resources in one BIF. Use `filter` to match member ResRefs or filenames and `dry_run` to preview. |
| `kq_rm` | `kq rm` | Write | Remove a resource from `override` or a writable container |

Each call runs the `kq` binary itself, so output and behavior match the CLI exactly, and the on-disk
index cache is shared. List-style tools default to a result `limit` (200 for `ls` and `graph`, 50
for `grep`) to protect the context window; pass `limit: 0` for everything. Output over 200 KB is
truncated with a note saying how to narrow the query.

### Client configuration

**One-click installers** (Cursor, VS Code, Claude Desktop `.mcpb`, Claude.ai, LM Studio, Goose, Raycast): **[kolto-labs.github.io/kotor-mcp](https://kolto-labs.github.io/kotor-mcp/)**.

**Claude Desktop**: download **[kotor-mcp.mcpb](https://kolto-labs.github.io/kotor-mcp/downloads/kotor-mcp.mcpb)** (double-click to install with a native game-folder picker), or use `claude_desktop_config.json` below.

**Gemini CLI**: install the repository extension (uses [`gemini-extension.json`](../gemini-extension.json)):

```bash
gemini extensions install https://github.com/kolto-labs/kotor-mcp
```

**Claude Code**: install the plugin (below), or register the server alone:

```bash
claude mcp add -s user kq -e KQ_INSTALL="/path/to/game" -- kq mcp
```

**ChatGPT Web / Claude.ai Web**: run the 1-command HTTPS bridge (`kq mcp --tunnel -i /path/to/game`), then use the launchpad at **[kolto-labs.github.io/kotor-mcp](https://kolto-labs.github.io/kotor-mcp/#web-bridge)** to auto-detect your live `https://.../mcp` URL and open the connector modal.

**Cursor** (`.cursor/mcp.json`), **VS Code** (`.vscode/mcp.json`, top-level key `servers`), and
most other clients accept the same shape:

```json
{
  "mcpServers": {
    "kq": {
      "command": "kq",
      "args": ["mcp"],
      "env": { "KQ_INSTALL": "/path/to/game" }
    }
  }
}
```

**Codex CLI** (`~/.codex/config.toml`):

```toml
[mcp_servers.kq]
command = "kq"
args = ["mcp"]
env = { KQ_INSTALL = "/path/to/game" }
```

**Smoke test** without a client:

```bash
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"cli","version":"0"}}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"kq_info","arguments":{}}}' \
  | kq mcp -i /path/to/game
```

Or explore interactively with `npx @modelcontextprotocol/inspector kq mcp`.

## The plugin

```text
/plugin marketplace add kolto-labs/kotor-mcp
/plugin install kq@kolto-labs
```

Contents and Cursor instructions: [`plugin/README.md`](../plugin/README.md). After installing, run
`/kq:setup`.

| Skill | Invocation | What it does |
|-------|------------|--------------|
| `kq-query` | Automatic | The query workflow: resolve the target, narrow, `which` before `cat` |
| `kq-formats` | Automatic | How to read each type's decoded output and cite field paths |
| `kq-edit` | Automatic | Safe edits, path syntax, Override/module destinations, dry-run diffs, `kq-typed-1` |
| `review` | Automatic or `/kq:review` | Load report for a mod: what loads, what it changes, broken references |
| `merge-mods` | Automatic or `/kq:merge-mods` | Three-way merge of two mods' edits to one resource |
| `setup` | `/kq:setup` | Install and connect |

## Other agents

Tools that read `AGENTS.md` (Codex, OpenCode, GitHub Copilot's coding agent, Windsurf, Aider with
`--read AGENTS.md`, and others) pick up the repository contract when this repo is the workspace. For
KotOR questions in any other workspace, connect the MCP server.

## Prompting tips

Name the target and the question:

> Which copy of `appearance.2da` loads in my install, and what does row 8 contain?

"Search the BIF files for Bastila" invites extraction. Ask instead: "find every dialogue that
mentions Bastila".
