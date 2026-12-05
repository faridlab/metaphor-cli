# metaphor-cli

> Type: **`cli-tool`**: the `metaphor` binary. It runs workspace commands itself and dispatches the rest to plugin binaries (`metaphor-schema`, `metaphor-codegen`, `metaphor-dev`, `metaphor-agent`) as subprocesses.

## Where things are

- `crates/metaphor-cli/src/main.rs`: the clap `Command` enum and the dispatch `match`; plugin commands go through `dispatch_plugin`.
- `crates/metaphor-cli/src/cmd_<name>.rs`: one file per native command (`cmd_build`, `cmd_doctor`, `cmd_sync`, ...), called from the dispatch arm.
- `crates/metaphor-cli/src/plugin_env.rs` and `cmd_plugins.rs` (`resolve_installed`): plugin lookup, `$METAPHOR_PLUGIN_BIN_DIR`, then `$PATH`, then `~/.metaphor/bin`.
- `crates/metaphor-workspace`: the `metaphor.yaml` / `metaphor.lock` schema. `metaphor-plugin-api`: traits staged for in-process plugins (not used by dispatch yet). `ui/`: the TypeScript UI behind `metaphor ui`. `npm/`: the npm installer.

## Rules

- A plugin's non-zero exit is wrapped as an error (`<binary> exited with status: …`), so `metaphor` itself exits 1, not with the plugin's code. Do not promise callers the plugin's exit code.
- **NEVER** write files or touch the network on a dry-run path; writing needs an explicit flag.
- Errors to stderr, data to stdout; commands likely to be scripted offer `--json`.
- Plugins stay separate binaries; never link one in.
- `docs/cli-reference.md` must match the clap surface: `crates/metaphor-cli/src/cli_reference_tests.rs` fails on a documented command or flag that does not parse, and on a command missing a section (its `UNDOCUMENTED_COMMANDS` list may only shrink). Update the reference in the same change as the flag.
- **MUST** read the target repo's own `CLAUDE.md` before editing another repo; the more local one wins.

<!-- rust-rules:start (full text: metaphora docs/handbook/rust-rules.md) -->
## Rust rules (NS01 to NS12)

Full text, with the reason for each rule: [`docs/handbook/rust-rules.md`](https://github.com/faridlab/metaphora/blob/main/docs/handbook/rust-rules.md) in metaphora. Cite the code (for example `NS04`) in reviews and commits.

- **NS01 Types carry the meaning:** newtypes and enums for ids, money and states; parse input once, at the boundary.
- **NS02 Never panic on input:** no `unwrap`, `expect`, indexing or unchecked arithmetic on request, file, env, row or message data; return a typed error.
- **NS03 Errors are typed, never swallowed:** `thiserror` in libraries, `anyhow` only in binaries; no `let _ =`, `.ok()` or `unwrap_or_default()` that hides a failure.
- **NS04 Ownership is designed, not appeased:** never add `clone`, `to_vec`, `to_owned`, `Rc`/`Arc`, `RefCell`/`Cell`, `Box`, indices, a split, a lifetime or `unsafe` only to make it compile. `Arc` for state shared across tasks is design, not appeasement.
- **NS06 Pure core, effects at the edge:** domain logic does no database, network, clock or env access; the edge passes those in.
- **NS07 Structure:** one concept per module, private or `pub(crate)` by default, dependencies point inward.
- **NS08 Comments and naming:** domain names, comments say why, every public item documented, no session jargon.
- **NS09 Reuse before writing:** search std, current dependencies and the framework first; promote shared code upstream, never copy it.
- **NS10 Dependencies:** each new crate justified, unused default features off.
- **NS11 Proof, tests, speed:** a fix starts with a test that fails on the old code; a speed claim comes with a measurement.
- **NS05 and NS12** are enforced: `unsafe_code = "forbid"` in `Cargo.toml` `[lints]`, and CI runs `cargo test --workspace` plus `scripts/lint-ratchet.sh check`; every `#[allow]` says why.
<!-- rust-rules:end -->
