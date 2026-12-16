---
name: kq-edit
description: >-
  Edit, create, convert, and pack KotOR or KotOR II (TSL) resources in place with kq — set GFF
  fields, 2DA cells, TLK entries, and SSF slots; export/import lossless kq-typed-1 JSON or 2DA
  CSV; pack/unpack .mod/.erf/.rim/.sav archives. Use when the user asks to modify a creature,
  item, dialogue, 2DA table, dialog.tlk, or module archive, scaffold a new resource, or remove a
  file from Override. Always preview install edits with dry_run first. Not for read-only lookups
  (use kq-query) or compiling NWScript/tslpatchdata mods.
---

# kq-edit

kq modifies GFF-family resources, 2DA tables (including K1 NUL-separated `global.rim` tables),
`dialog.tlk`, SSF soundsets, and ERF/MOD/RIM/SAV archives atomically with automatic backups.

## 1. Edit workflow (safety first)

1. **Resolve first.** Run `kq_which` (`kq which`) to confirm where the resource lives and what will
   shadow or win.
2. **Preview with `dry_run`.** Pass `dry_run: true` (`--dry-run`) on `kq_set`, `kq_unset`,
   `kq_add`, `kq_new`, `kq_import`, or `kq_rm`. It returns a `kq-delta-1` diff and writes nothing.
3. **Apply and check `effective`.** Every install write returns `{ written, backup, effective,
   shadowed_by }`. If `effective` is `false`, a higher-precedence copy (usually `Override/`) shadows
   the file you wrote.

## 2. Path syntax

- **GFF** (`utc`, `uti`, `dlg`, `are`, `git`, `ifo`, `jrl`, `gui`, ...):
  - Dot-bracket `ClassList[0].ClassLevel` or TSLPatcher backslash `ClassList\0\ClassLevel`.
  - Localized strings (`ExoLocString`) require a trailing selector: `FirstName(lang0)` or
    `FirstName(strref)`.
  - Missing fields require `--type` (`type` in MCP): `Byte`, `Char`, `Word`, `Short`, `Dword`,
    `Int`, `Dword64`, `Int64`, `Float`, `Double`, `ExoString`, `ResRef`, `ExoLocString`, `Void`,
    `Struct`, `List`, `Orientation`, `Position`, `StrRef`.
- **2DA**: `<row>.<column>` (`0.cost`) or `@<rowlabel>.<column>` (`@human.appearance`). `unset` resets
  a cell to `****`. Note: 0-row empty `iprp_*.2da` stubs cannot be re-encoded by upstream `2DA-28`.
- **TLK**: `<strref>.<field>` where field is `text`, `sound`, `sound_length`, `volume_variance`,
  `pitch_variance`, or `flags`.
- **SSF**: exact `ENTRY_LABELS` name, case-insensitive (e.g. `Battlecry 1`, `Low health`).

## 3. Destinations & backups

| Target kind | Default destination | Override options |
|---|---|---|
| Indexed ResRef in install | `Override/<resref>.<ext>` | `--to override`, `--to module:<name>`, `-o <FILE>` |
| Standalone file on disk | Refused unless `--in-place` or `-o` | `--in-place`, `-o <FILE>` |

Every overwrite creates a timestamped backup under `<data_local_dir>/kq/backups/<install-id>/<UTC>/`
unless `--no-backup` is passed.

## 4. Lossless `kq-typed-1` JSON

Use `kq export <TARGET> --format typed` and `kq import <FILE>` when editing full structures or
scripting bulk changes. Unlike `kq cat` (which merges integer widths and `ExoString`/`ResRef`),
`kq-typed-1` records exact GFF field types, ordering, `struct_id`, `ExoLocString` substrings,
TLK `language_id`/`size`, 2DA row labels, and archive member metadata/bytes:

```json
{
  "schema": "kq-typed-1",
  "format": "GFF",
  "file_type": "UTC ",
  "struct_id": 4294967295,
  "fields": [
    { "label": "Tag", "type": "ExoString", "value": "c_hero" },
    { "label": "HitPoints", "type": "Short", "value": 45 }
  ]
}
```
