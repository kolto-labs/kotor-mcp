# Compiler evidence and syntax inventory

The baseline is [odynsscomp d265fd6](https://github.com/kolto-labs/odynsscomp/tree/d265fd68f0fbccbee241881ff9c8aa1841bf8d44) plus the companion working-tree changes for source-relative includes and the `scan_syntax` example. Its `NOTICE` traces the reference implementation to Torlack's NWN Tools, Hazard and tk102's KotOR port for stoffe (v0.03b). That establishes a mod compiler target. The retail build tool and flags for a given BioWare or Obsidian release remain unknown.

## Reproduce the syntax pass

From the companion odynsscomp checkout with [the corpus at 651f63b](https://github.com/kotor-vendor/kotor-decompiled-scripts/tree/651f63b3101738e46596d063fba4b621f851e1cc) alongside it, run

```sh
cargo test --locked --workspace --all-targets
cargo run --release --locked -q -p odynsscomp --example scan_syntax -- \
  ../kotor-decompiled-scripts K1=K1/Data/scripts.bif \
  TSL/Vanilla=TSL/Vanilla/Data/Scripts > /tmp/nss_frontend.jsonl
sha256sum /tmp/nss_frontend.jsonl
```

The scan visits each NSS file, including include-only sources. It supplies the four engine type names `effect`, `event`, `location` and `talent` for parsing. It never assigns action IDs or emits NCS. Mappings apply only to the named subtree, in command-line order. TSLRCM is a separate comparison set with sibling lookup only. The scanner rejects symlinks and ASCII case collisions. It reports the first failing stage and diagnostic, counts of errors and warnings, and the ordered list of resolved includes after successful expansion. An empty list on a preprocessor error means the expansion failed. Each missing include can hide further problems.

| Scope | NSS | Parsed | Missing include | Syntax error | Parsed with warnings |
| --- | ---: | ---: | ---: | ---: | ---: |
| K1 | 13,112 | 13,112 | 0 | 0 | 0 |
| TSL/Vanilla | 5,065 | 4,737 | 327 | 1 | 1 |
| TSL/TSLRCM | 5,141 | 5,140 | 0 | 1 | 1 |

Two complete scans produced identical JSONL bytes with SHA-256 `ef28429322daeeeb43a1b73950529d94844a729bd6abc887fbb103623df3a917`. Of 23,318 inputs, 1,977 expanded one or more includes. The first missing include was `k_inc_debug` in 255 TSL vanilla files. Substituting the K1 header could silently change TSL globals, defaults and emitted code.

Two findings recur in both TSL trees. In `207TEL*/a_czerka.nss` line 170, `unknown unknown1` receives the result of `EventUserDefined` and passes it to `SignalEvent`. The inferred type `event` is consistent with 36 matching K1 declarations and TSL calls passing this result directly. In `103PER*/k_destroytu.nss` the lexer ignores twelve `@` characters across four occurrences of the identifier `o@@@`. The quoted tag `"@@@"` is data. Trial copies with the type replaced and the identifier reduced to its lexer spelling `o`, respectively, parsed without diagnostics. Neither trial establishes an original spelling or byte equivalence. Those initial trials left the checkout untouched. See the [later applied changes](recovery.md).

## Calibrate the compiler

1. Establish the game, version, distribution, platform, archive path, resource identity and any duplicate or override layers. Hash the original NCS, NSS, compiler binary, routine table and ordered include contents with SHA-256. Work from an isolated, immutable per-release snapshot. Keep the output separate.
2. Obtain the matching stock `nwscript.nss`. In `crates/odynsscomp/src/nwscript.rs`, IDs count bodyless prototypes from zero and globals supply inline constants. The game flag alone cannot authenticate a table. The companion `tests/frontend_corpus.rs` expects 772 K1 and 877 K2 prototypes with `Random` first in its fixtures. Treat those counts as checks on those fixtures only. Use a trusted, self-contained table because its loader has a separate preprocessor.
3. Build with `cargo build --release --locked -p odynsscomp-cli`. Invoke the resulting executable with absolute paths in a fresh working directory. For example, with `GAME` equal to 1 or 2 and all input variables pointing at the same release, run

   ```sh
   "$COMPILER" --game "$GAME" --nwscript "$TABLE" --restrict-includes \
     -i "$INCLUDES" "$SOURCE" -o "$TEMP/candidate.ncs" &&
   cmp "$ORIGINAL" "$TEMP/candidate.ncs"
   ```

4. Rebuild every consumer whenever an include changes. Keep every discrepancy, including length or header differences. Before altering source to explain a mismatch, compare known paired source and binary from the same release and rerun with an independent compiler if available. The companion `tests/differential.rs` expects a reference executable and its table under each of `$ODYNSSCOMP_REF_DIR/{k1,k2}`, plus Wine on Linux. The reference executable can exit successfully on compiler errors. Check its stdout and fresh output. The differential tests can skip without these assets, and `tests/golden.rs` ignores the shipped corpus test by default. The README's successful mod-compiler comparisons cannot be counted as retail verification.

## Byte-sensitive behavior

- `preprocessor.rs` decodes bytes one-to-one. Preserve high bytes in literals. Include lookup uses the including file's directory, then the main directory and ordered additional roots. Extensions become `.nss`. Exact names take precedence over ASCII case-insensitive fallback. Duplicate suppression uses a lowercased resolved path. Keep original ordering and reject ambiguous filenames.
- At baseline, `compile_file` passed only the basename to the preprocessor. This allowed a working-directory header to override a sibling even under `--restrict-includes`. The companion fix preserves the full source path. Run `cargo test --locked -p odynsscomp-cli --test includes` to reproduce the regression check. Before the fix, changing working directories changed byte offset 28 from 77 to 99 in a synthetic constant-load test.
- `sema.rs` lays out globals and fields in declaration order and emits reachable routines. Even a struct declaration can create a globals block. A matching binary cannot identify uncalled routines or settle include provenance.
- `codegen.rs` deliberately ignores the optimization level as reflected in the updated CLI help. With the companion fixtures `hello.nss` and `nwscript_stub.nss`, default and `-O` produced identical 164-byte files (SHA-256 `ac40edce3a6e8557555feb62128620f5c66e1ca901de03244d06dc4c48115981`). Preserve redundant jumps, short-circuit behavior and cleanup around loop exits. The compiler documents an extra jump for an absent else, evaluation of both operands for logical OR and bare jumps on break and continue. Confirm each against the actual target before inferring historical control flow.
