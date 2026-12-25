# metaphor-cli

> Type: **`cli-tool`**: the `metaphor` binary. It runs workspace commands itself and dispatches the rest to plugin binaries (`metaphor-schema`, `metaphor-codegen`, `metaphor-dev`, `metaphor-agent`, `mobydock`) as subprocesses.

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

Every Rust change follows NS01 to NS12 (types carry meaning, never panic on input, typed errors,
designed ownership, contained unsafe, pure core, structure, naming, reuse, dependencies, proof,
the CI gate). Full text: [`docs/handbook/rust-rules.md`](https://github.com/faridlab/metaphora/blob/main/docs/handbook/rust-rules.md)
in metaphora. Cite the code (for example `NS04`) in reviews and commits.

Enforced here: `unsafe_code = "forbid"` in `Cargo.toml` `[lints]` (NS05), and CI runs `cargo test --workspace` plus `scripts/lint-ratchet.sh check` (NS12; every `#[allow]` says why), a thin wrapper that runs backbone-framework's shared `scripts/rust-gate.py` at the commit `scripts/rust-gate.pin` names and holds `ci/rust-gate.baseline` (findings per folder and lint, unformatted files per folder; counts may only go down; lower it with `scripts/lint-ratchet.sh update`, which refuses a rise).
<!-- rust-rules:end -->
