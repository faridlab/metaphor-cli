# CLI reference

Every `metaphor` subcommand. Core commands (`init`, `list`, `add`, `sync`, etc.) are implemented in-process; plugin commands forward to external plugin binaries via subprocess.

## Synopsis

```
metaphor [-v|--verbose] <command> [args...]
```

## Global flags

| Flag | Effect |
| --- | --- |
| `-v`, `--verbose` | Sets `RUST_LOG=debug` and initializes `env_logger` before dispatching. Available on every subcommand. |
| `--help`, `-h` | Print help. Works at every level. |
| `--version`, `-V` | Print the binary version. |

Every invocation prints a two-line banner before running the command:

```
⚡ Metaphor CLI
Orchestrate independent project repos
```

## Exit codes

- `0` — success.
- `1` — any error: a plugin that exited non-zero (reported as `<plugin> exited with status: <code>`; the plugin's own code is not passed through), or a workspace error (e.g. `metaphor.yaml already exists`, `metaphor.yaml not found`). `metaphor doctor` uses `1` for a failed check.

If a plugin binary cannot be spawned at all (not installed, not executable), the error is `failed to spawn <plugin> — is it installed?`.

---

## Core commands

### `metaphor init`

Initialize a new workspace — either scaffolded from the workspace template, or bare.

| Flag / arg | Effect |
| --- | --- |
| `<name>` | Create `./<name>` from the workspace template. Omit to init the current directory bare. |
| `--template <URL>` | Clone from `<URL>` instead of the default template repo. |
| `--bare` | Skip the clone; just write an empty `metaphor.yaml` in the current directory. |

**With a name** — clones the [`metaphor-workspace`](https://github.com/faridlab/metaphor-workspace)
template into `./<name>` (the workspace analogue of `module create` cloning `backbone-module`):

1. `git clone --depth 1 <template> <name>`.
2. Removes the template's `.git` — the result is a fresh workspace, not a fork.
3. Stamps the template placeholders across every UTF-8 text file: `__project__` → `<name>`
   (identifiers), `__PROJECT__` → `Name` (prose and titles). Binaries are skipped.
4. Overwrites the template's usage-guide `README.md` with a product README for `<name>`.
5. `git init` — fresh history.

Errors if `./<name>` already exists. The default template is SSH
(`git@github.com:faridlab/metaphor-workspace.git`) because the repo is private — pass `--template`
with an HTTPS URL for a public fork. A clone failure reports whether the repo is reachable.

```bash
metaphor init acme
# → 📥 Cloning workspace template from git@github.com:faridlab/metaphor-workspace.git
# → ✅ Workspace 'acme' created from the metaphor-workspace template (12 file(s) stamped)
# →    Next: cd acme && metaphor sync && metaphor doctor
```

**Bare** — `--bare`, or no name at all:

- Writes `metaphor.yaml` with `version: 1` and an empty `projects` list.
- Refuses to overwrite an existing manifest (`metaphor.yaml already exists at …`).

```bash
mkdir my-workspace && cd my-workspace
metaphor init --bare
# → Initialized empty metaphor workspace at …/metaphor.yaml
```

### `metaphor list`

List projects registered in the workspace.

- Reads `metaphor.yaml` from the **current working directory**.
- Errors if no manifest is found (`metaphor.yaml not found in <cwd> or any parent directory`).
- Prints `No projects registered.` when the list is empty.
- Otherwise prints `<n> project(s):` followed by one line per project:
  - Local projects: `  - <name> [<ProjectType>] path=<path>`
  - Remote projects: `  - <name> [<ProjectType>] path=<path> remote=<url> ref=<ref-or-HEAD>`

### `metaphor graph`

Print the project dependency graph derived from each project's
[`depends_on`](workspace.md#depends_on).

| Flag | Effect |
| --- | --- |
| `--json` | Emit structured JSON: `{ "version": 1, "data": { "nodes": [...], "edges": [{"from","to"}, ...] } }`. |
| `--focus <name>` | Show only the subgraph reachable from `<name>` via `depends_on` edges. Errors with `unknown project '<name>'` if the project isn't in the manifest. |

Text output is an indented listing: each project on its own line with its
direct dependencies listed beneath it as `  └─ <dep>`. Projects are printed
in sorted order.

Errors:
- `cycle detected among projects: <a, b, ...>` — unreachable today because the
  loader rejects cycles via `Manifest::validate`, but surfaces if a cycle is
  ever introduced at runtime.

### `metaphor info`

Summarize the workspace and the project cwd is currently inside. Useful after `cd`-ing deep into a project to confirm "yes, metaphor sees this."

| Flag | Effect |
| --- | --- |
| `--json` | Emit the report under the standard `{ "version": 1, "data": ... }` envelope. |

Text output:

```
workspace: /Users/you/my-workspace
current project: billing-api (BackendService)
  path: ./services/billing-api
  resolved: /Users/you/my-workspace/services/billing-api
  depends_on: billing-domain
  depended-by: billing-web
projects: 3 registered
```

**How "current project" is determined.** The project whose `resolved_path` is the longest path-component-wise prefix of cwd wins. `/ws/api` is not a prefix of `/ws/api-v2` — the match is component-aware, matching [`--affected`](#metaphor-lint--affected--base-ref)'s file-to-project mapping rule. If cwd isn't inside any registered project, the command prints `current project: (not inside any registered project)` and exits 0.

**Known limitations.**
- Paths are **not canonicalized** before comparison. A workspace accessed via a symlinked path (e.g. `/home/alice -> /Users/alice`) may fail to match if `find_and_load` returns one form and `std::env::current_dir` returns the other. Workaround: invoke from the canonical path, or canonicalize `metaphor.yaml`'s `path:` entries to absolute paths.
- If a project is registered at `path: .` (the workspace root itself is a project), it matches every cwd under the workspace. Any **nested** project under a strictly deeper `path:` still wins via the longest-prefix rule, but this overlap can be surprising — prefer distinct paths.

### `metaphor ui` (interactive mode)

Launches the interactive terminal UI: a workspace overview screen (apps, environments, deployed versions, health), a searchable command browser — Enter runs with defaults and o opens the options sheet; only destructive commands confirm — plus a streaming run view with Ctrl+C cancel. Built with Ink; requires the separate `metaphor-ui` npm package.

- **Install:** `npm install -g @metaphora/metaphor-ui` (Node.js >= 20). `METAPHOR_UI_BIN` points the launcher at a specific binary for dev/testing.
- **Bare `metaphor` on a TTY** tries the UI first; without `metaphor-ui` installed it prints the install hint and falls back to the REPL.
- The launcher exports `METAPHOR_LAUNCHER` so the UI always queries the binary that started it.

### `metaphor manifest`

Prints metaphor's full command tree by introspecting its own clap definitions — the source of truth the interactive UI renders menus from, so menus cannot drift from the real CLI.

- Default: indented text tree.
- `--json`: stable `{version: 1, data: ...}` envelope with per-command name, about, aliases, hidden, trailing-var-arg markers, and per-flag detail (help, defaults, possible values, num_args, global). Auto-added `help`/`version` args are omitted.

### `metaphor overview`

Workspace state at first sight, in one read-only pass: workspace identity, the current project, runtime apps with local version + git branch + dirty flag, deployment environments from `metaphor.deploy.yaml` joined with the last successful record in `deployment/history/<env>.jsonl` (which service runs which version where, when, by whom), plugin install state, and a doctor-style health tally. Env-file contents are never read or emitted. Missing pieces become null sections with a hint, never errors.

- Default: compact text summary.
- `--json`: stable envelope, same sections.

### `metaphor repl`

Interactive REPL for driving metaphor from one prompt instead of invoking the binary per command. Same subcommands, same flags — no special vocabulary.

Two entry points:

- **`metaphor repl`** — explicit. Works everywhere (including piped stdin for scripting/tests).
- **`metaphor ui`** — the newer interactive surface; see above. Bare `metaphor` on a TTY tries the UI first and falls back here.
- Inside either interactive mode, everything runs by spawning the real binary, so exit codes and output are exactly what a shell would see.

Inside the loop:

| Input | Effect |
| --- | --- |
| any subcommand | Parsed like a real CLI invocation (`list`, `show project api`, `build --all --dry-run`, …). Shell-style quoting is honored. |
| `help` / `?` | Print the built-in table and every registered subcommand with its one-line description. |
| `clear` | Clear the screen. |
| `exit` / `quit` / `:q` / `Ctrl-D` | Leave. |
| `Ctrl-C` | Abandon the current line; stay in the loop. |
| bogus input | Prints the error and keeps the loop alive — a typo doesn't eject you. |

**History.** Up/Down recalls previous lines. Persisted across sessions to `$XDG_DATA_HOME/metaphor/repl-history` (or `~/.local/share/metaphor/repl-history` / the platform equivalent).

**Nested REPLs are refused** — typing `repl` inside the REPL errors with "already in a repl".

**Banner.** The metaphor banner prints once at startup; individual commands don't re-print it, so the REPL output stays tidy.

### `metaphor doctor`

Diagnostic runner. Walks a standard set of checks against the workspace and prints `[OK]` / `[WARN]` / `[FAIL]` lines with hints. Exits non-zero iff any check fails.

| Flag | Effect |
| --- | --- |
| `--json` | Emit the full report under the standard `{ "version": 1, "data": ... }` envelope. |

Checks, by category:

**workspace**
- `manifest valid` — implicitly OK if load succeeded.
- `git available` — WARN if `git` isn't on `$PATH`; `metaphor build`'s `{git_sha}` tags and `--affected` need it.
- `docker available` — only emitted when at least one project has a `Dockerfile`. WARN if `docker` isn't on `$PATH`.

**projects** (per project)
- `directory exists` — **FAIL** if the project's `resolved_path` is missing. This is the only project-level FAIL — everything else is advisory.
- `missing .dockerignore` — WARN if a `Dockerfile` exists but `.dockerignore` does not. Hint tells the user what minimal content to drop in.
- `metaphor.env.yaml invalid YAML` / `metaphor.build.yaml invalid YAML` / `compose.fragment.yml invalid YAML` — WARN if any convention file is unparseable. Absent files are skipped silently.

**git hooks** (the workspace and each working clone)
- WARN for a repository whose hooks do not run, with the fix; an exempt project is listed with its reason. See `metaphor hooks check`.

**AI consistency** (the workspace root; warnings only)
- One line per piece of the setup that makes an AI agent behave the same in every workspace, with a fix hint for each missing one: `CLAUDE.md` holds an `## AI consistency` section; `docs/agent/rules.md` exists; `scripts/claude-hooks/guard.sh` exists and is executable; `.claude/settings.json` is valid JSON and a hook command runs `guard.sh`; `.githooks/commit-msg` and `.githooks/pre-push` exist and are executable; `core.hooksPath` is `.githooks` (the same test as **git hooks**); `docs/risk-register.md` exists; `docs/chaos/README.md` exists.
- When any piece is missing, a last line counts them and names the template repo to copy them from, `faridlab/metaphor-workspace`.

**plugins**
- For each known plugin (`metaphor-schema`, `metaphor-codegen`, `metaphor-dev`, `metaphor-agent`, `orcargo`): OK if discovered via `$METAPHOR_PLUGIN_BIN_DIR`, `$PATH` or `~/.metaphor/bin`, WARN otherwise.

**Exit code.** `0` when every check is OK or WARN, `1` when any check is FAIL. Ship `doctor` as a pre-flight in CI to catch drift before a build.

### `metaphor commit-guard`

Refuses planning shorthand and AI attribution in commit messages and in the comments a change adds, so a message or comment still makes sense a year later, without the conversation it was written in (rust-rules NS08). It needs no workspace: a repository's git hooks run it.

```bash
metaphor commit-guard commit-msg .git/COMMIT_EDITMSG    # the commit-msg hook
metaphor commit-guard added-comments origin/main...HEAD # the comments a range adds
metaphor commit-guard pre-push origin                   # the pre-push hook; reads git's lines on stdin
metaphor commit-guard history -n 300                    # audit the last 300 messages; rewrites nothing
```

| Flag | Effect |
| --- | --- |
| `--see <url>` | The page each `see:` line points at (also `METAPHOR_COMMIT_GUARD_SEE`). Default: the handbook's NS08 section. |

What it refuses: an AI attribution line (`Generated with Claude`, the robot emoji, a `Claude-Session:` trailer, a claude.ai/code link), a `Co-Authored-By:` trailer, wave or pass labels (`W2 P3`, `wave 4`, `pass 2`), plan phase names (`phase 2`), council references, spec or test ids standing alone (`H-7`), test-matrix scores (`44/44`, `12/12 green`), and plan item numbers (`plan item 3.2`, a subject that opens `3.2:`). In a comment an id may follow a plain sentence as a pointer, and a line may opt out with `commit-guard:allow <reason>` (a compiler pass, a protocol phase). Comments are read only in source files, never in `docs/`, `artifacts/`, `design/`, generated output or lock files. `pre-push` checks only the commits the remote's `main` does not hold, and a merge subject is git's own. Each finding names its place and rule, and each rule fired is followed once by a `fix:` and a `see:` line.

**Exit code.** `0` clean, `1` a finding, `2` a usage error. When git or a file cannot be read it says so and exits `0`: a broken checker never blocks a commit.

### `metaphor hooks check`

Reports the repositories whose git hooks do not run. A clone whose `core.hooksPath` does not point at its own `.githooks` folder runs no commit-msg check and no pre-push gate, and nothing says so. It checks the workspace itself and each working clone in `metaphor.yaml` that is checked out (a project that is not a pinned module or crate). From a linked worktree of the workspace it checks the main checkout, where the clones live.

```bash
metaphor hooks check                       # every repository, one line each
metaphor hooks check --quiet               # only the repositories with a problem
metaphor hooks check --path apps/web --json
```

| Flag | Effect |
| --- | --- |
| `--quiet` | Print only the repositories with a problem. |
| `--json` | Emit `{ "repos": [ { name, path, kind, status, problems, reason, fix } ] }` under the standard envelope. |
| `--path <dir>` | Check only that repository, with its exemption from the manifest. |

Per repository: `core.hooksPath` is `.githooks` (or the absolute path of that folder), the folder holds a `pre-push` hook, and every hook git runs by name is executable (helpers the hooks source need not be). A problem line is followed by its fix. A project that carries no hooks on purpose says why in the manifest, and is listed as `exempt` with that reason:

```yaml
- name: tracker
  type: docs-site
  path: apps/tracker
  pin: false
  git_hooks:
    exempt: "the tracker CLI commits and pushes this repository on its own"
```

`metaphor doctor` reports the same under **git hooks**, as warnings.

**Exit code.** `0` when every repository runs its hooks or is exempt, `1` when one does not.

### `metaphor show projects`

JSON-friendly inspection of the full project list.

| Flag | Effect |
| --- | --- |
| `--json` | Emit `{ "version": 1, "data": { "projects": [...] } }`. Each project is serialized with every manifest field (`name`, `type`, `path`, `remote?`, `ref?`, `depends_on`). |

Without `--json`, this is identical to `metaphor list`.

### `metaphor show project [<name>]`

JSON-friendly detail view for a single project. **`<name>` is optional** — when omitted, the project is auto-detected from cwd using the same rule as [`metaphor info`](#metaphor-info).

| Flag | Effect |
| --- | --- |
| `--json` | Emit `{ "version": 1, "data": { "project": {...}, "resolved_path": "<absolute path>" } }`. |

Without `--json`, prints a labeled block: `name`, `type`, `path`, `resolved`, and `depends_on`. For projects with a `remote`, `remote` and `ref` lines are also shown.

Errors:
- `project '<name>' not found in workspace` if the name was given but doesn't match.
- `not inside a registered project (cd into one or pass a name)` if no name is given and cwd isn't inside any registered project.

### `metaphor plugin`

Manage plugin binaries.

Subcommands:

| Command | Effect |
| --- | --- |
| `metaphor plugin add <name>[@<version>]` | Download a known plugin from its GitHub release and install it. Default version is `latest`. |
| `metaphor plugin list [--json]` | Same as `metaphor plugins` below. |

**`metaphor plugin add`** — installs the matching release asset into `$METAPHOR_PLUGIN_BIN_DIR` if set, otherwise `~/.metaphor/bin` (created if missing). Requires `curl` and `tar` on `$PATH`. Only the known plugin names (`metaphor-schema`, `metaphor-codegen`, `metaphor-dev`, `metaphor-agent`, `orcargo`) are accepted; arbitrary plugins wait on the in-process registry.

Example:

```bash
metaphor plugin add metaphor-dev@latest
metaphor plugin add metaphor-schema@0.1.0
```

Errors:
- `unknown plugin '<name>'. Known plugins: …` if `<name>` isn't in the known set.
- `unsupported platform: <os>-<arch>` on a host that doesn't match one of the four published targets (`{x86_64,aarch64}-{apple-darwin,unknown-linux-gnu}`).
- `download failed: <url>` if the tag doesn't exist or the asset is missing — check the plugin repo's releases page.
- `tarball did not contain '<name>' at its root` if the release asset doesn't follow the contract in [plugins.md § Release asset contract](plugins.md#release-asset-contract).

After install, the command prints the installed path and `<plugin> --version` output. If the install directory isn't on `$PATH` and `METAPHOR_PLUGIN_BIN_DIR` isn't set, a note shows the two ways to make metaphor find it.

### `metaphor plugins`

List the plugin binaries this `metaphor` install can see. Equivalent to `metaphor plugin list`.

| Flag | Effect |
| --- | --- |
| `--json` | Emit the list under the stable `{ "version": 1, "data": { "plugins": [...] } }` envelope. |

Text output shows each known plugin (`metaphor-schema`, `metaphor-codegen`, `metaphor-dev`, `metaphor-agent`, `orcargo`) with `✓`/`✗` installed status, the subcommands it backs, the resolved path (if installed), and the output of `<plugin> --version`.

Discovery uses the same rules as command dispatch: `$METAPHOR_PLUGIN_BIN_DIR` first, then `$PATH`, then `~/.metaphor/bin`. See [plugins.md](plugins.md).

### `metaphor cache`

Manage the task-result cache. See the "Running across many projects" section below for when entries are written and what invalidates them.

Subcommands:

| Command | Effect |
| --- | --- |
| `metaphor cache clear` | Remove every cache entry. Prints the count and byte total removed. |
| `metaphor cache stats [--json]` | Show the cache root directory, the number of entries, total bytes on disk, and the newest entry's timestamp. |

Both require a workspace — they walk up from cwd to find `metaphor.yaml` (the cache lives at `<workspace_root>/.metaphor/cache/`). Add `.metaphor/` to your `.gitignore`.

### `metaphor build`

Run `docker build` in each selected project, tagging images consistently. Implements [PLAN.md D-2](DEPLOYMENT.md#d-2-metaphor-build---all---affected).

| Flag | Effect |
| --- | --- |
| `--all` / `--projects=a,b` / `--affected` | Project selection — exactly one required. Same semantics as the passthrough flags. |
| `--base <ref>` / `--head <ref>` | Git refs for `--affected`. Defaults: `main`, `HEAD`. |
| `--parallel <N>` | Concurrent project builds. Default: `1`. |
| `--continue-on-error` | Keep building remaining projects after a failure. |
| `--tag <template>` | Repeatable. Placeholders: `{name}`, `{git_sha}`, `{version}`. Default: `{name}:{git_sha}`. |
| `--dockerfile <name>` | Workspace-wide Dockerfile filename (relative to each project root). Default: `Dockerfile`. Per-project override available via `<project>/metaphor.build.yaml`. |
| `--push` | `docker push` every tag after a successful build. |
| `--dry-run` | Print the docker commands that would run. |

Each project is built with `docker build -f <dockerfile> -t <tag…> .` from its own `resolved_path`. A missing `docker` binary or Dockerfile is the project's failure — reported per-project in the summary line.

**`{git_sha}` is per-project** — `git rev-parse HEAD` runs inside each project's directory, falling back to the workspace sha when the project isn't its own git repo. Tags don't collide across projects that share a name but have independent histories.

**Per-project overrides** via an optional `<project>/metaphor.build.yaml`:

```yaml
dockerfile: Dockerfile.api        # overrides workspace-wide --dockerfile
tags:                             # added to tags from --tag; deduped
  - acme/{name}:latest
  - acme/{name}:stable
```

**`--dry-run` output is shell-quoted** so the printed `docker build …` line is safe to copy-paste into a shell.

### `metaphor compose generate`

Merge each project's `compose.fragment.yml` into a workspace-level `docker-compose.yml`. Implements [PLAN.md D-3](DEPLOYMENT.md#d-3-metaphor-compose-generate).

| Flag | Effect |
| --- | --- |
| `--out <path>` | Output path. Default: `<workspace_root>/docker-compose.yml`. |
| `--write` | Write to disk. Without this, the generated YAML prints to stdout (dry-run). |

A fragment is the **service body** (`image`, `build`, `volumes`, etc.) — **not** a full compose file. The command refuses fragments that contain a top-level `services:` key. Projects without a fragment are silently skipped; the command fails only if *no* project declares one.

### `metaphor env check`

Validate that every required env var declared in each project's `metaphor.env.yaml` has a value. Implements [PLAN.md D-4](DEPLOYMENT.md#d-4-env-schema-per-project).

| Flag | Effect |
| --- | --- |
| `--projects=a,b` | Limit to these projects. |
| `--json` | Emit the report under the standard `{ "version": 1, "data": ... }` envelope. |

Lookup order for each var: **process environment → per-project `<project>/.env` → workspace-root `.env` → declared `default:`**. A per-project `.env` value always wins over the workspace `.env`, so "this service needs THIS value" overrides the shared default. Missing required vars cause a non-zero exit and a `MISS` line in the text report; the error also enumerates every missing `project::VAR_NAME` pair. `secret: true` entries are flagged `[secret]` in output but their values are never read or printed.

**`.env` parser.** Supports blank lines, full-line `#` comments, optional `export ` prefix, double/single-quoted values (quotes stripped, inner `#` kept literal), and unquoted values with trailing `# comment` stripped. No escape sequences, no `$VAR` interpolation — enough for the vast majority of hand-written `.env` files.

### `metaphor env contract`

Check that a workspace's compose files, their `.env.*.example` files and the env vars each backend service reads agree. The example beside a compose file is that stack's contract. The command reads only `*.example` files, never a real `.env`.

| Flag | Effect |
| --- | --- |
| `--root <DIR>` | Workspace root (default: the workspace around the current folder). |
| `--deployment <DIR>` | Folder holding `compose*.yaml` and `.env.*.example` (default: `<root>/deployment`). |
| `--service <DIR>` | A backend service checkout; repeat it for several (default: every `backend-service` project in `metaphor.yaml`). |
| `--allowlist <FILE>` | The reasoned exceptions (default: `<deployment>/env-contract.allowlist`, when present; a named file must exist). |
| `--see <URL>` | The page each `see:` line points at (env `METAPHOR_ENV_CONTRACT_SEE`). |
| `--quiet` | Print findings only, not the list of documented defaults. |

What it checks:

1. **Compose references.** Each `${VAR}`, `${VAR:?msg}` or `$VAR` that has no default must have an active `VAR=` line in the matching example. `compose.<name>.yaml` pairs with `.env.<name>.example`, and `compose.yaml` pairs with `.env.prod.example`. A reference with a real default is listed as one of the stack's documented fallbacks.
2. **Empty defaults.** `${VAR:-}` and `${VAR-}` hand the service an empty string, so they fail unless the variable is allowlisted as `empty-default`.
3. **Service reads.** These are the variables a service reads: `env::var("X")`, the quoted names in a file that reads env through a lookup, and `${VAR}` in its `config/*.yml`. Each one must be declared for the dev and prod stacks: in the example, as a key under compose `environment:`, or, for prod, in the service's own `.env.prod.example`. A commented `# VAR=` line counts as declared, since it documents an optional variable. A variable allowlisted as `required` must be set for real in every stack.

The allowlist holds one entry per line, `<kind> <NAME> <reason of at least 10 characters>`. Its kinds are `empty-default`, `required`, `service-read`, `service-read-dev` and `service-read-prod`. An entry that no longer matches anything fails the run, so the list cannot rot.

Each kind of finding prints a `fix:` and a `see:` line once. The exit status is 0 when the check is clean, 1 when there are findings, and 2 when the check could not run (for example, a service that is not a git checkout).

```
metaphor env contract --quiet --allowlist deployment/scripts/env-contract.allowlist
```

### `metaphor shell check`

Checks a repository's shell scripts. `metaphor shell update` rewrites the shellcheck baseline, and `metaphor shell guard` compares it with `origin/main`. Exit codes: 0 clean, 1 findings, 2 the check could not run (no shellcheck, or no `origin/main` for `guard`).

| Flag | Effect |
| --- | --- |
| `--root <DIR>` | The checkout whose scripts to check (default: the git checkout around the current folder). |
| `--paths <P>...` | Paths to check, relative to the root (default: `deployment .githooks`). |
| `--baseline <FILE>` | The shellcheck ratchet, relative to the root (default: `deployment/scripts/shell-hygiene.baseline`). |
| `--see <URL>` | The page each `see:` line points at (env `METAPHOR_SHELL_SEE`). |
| `--changed` | `check` only: run shellcheck on just the files changed against `origin/main` or not yet committed. The text checks always read every file. |

The checks:

1. **shellcheck at its default severity, against a per-file ratchet.** Each baseline row is `<file> TAB shellcheck TAB <count>`. A file may not go above its recorded count, and a file with no row must be clean. When a count falls, the run asks for `metaphor shell update`, which refuses to write a count that rose.
2. **Strict mode.** A bash script must set `-e` and `pipefail`, and a POSIX sh script must set `-e`. A script that must keep going past a failed command says `# strict-mode-ok: <reason>` in its first 40 lines. A shell file with no shebang is a sourced fragment and is skipped.
3. **Loopback.** `localhost` as the host of a database URL, or in a health check or probe, must be `127.0.0.1`. On a dual-stack machine, `localhost` resolves to `::1` first. `*.localhost` names are fine. The check reads shell files, compose files and `.env` examples. A line that must keep `localhost` says `localhost-ok: <reason>`.
4. **Disables say why.** A `# shellcheck disable=SCnnnn` line needs a comment line directly above it, or text after the codes.

```
metaphor shell check --changed
metaphor shell guard --baseline scripts/shell-guard.baseline
```

### `metaphor brief`

Builds one short page per tracker issue for an AI agent to read before it starts work, so it does not read every rule page and search by guesswork. It gathers only what the issue needs from sources that already exist, and is sure only of what the issue names exactly:

- the issue, its status read as the page is built, and its latest three comments (`dit -W <tracker> issue show`), with the issue's checkpoint summary first when it has one;
- one section per place the work is in. An app gets the files the issue names (paths with or without `src/`, bare file names, migration stamps, the enforcers of the spec rules it cites by id or by a rare error code, the hook file of each state machine it names, the homes of the code names it uses), where things live, the spec rules on those files, their users one step out (`dit code users`) and the tests beside both, the users in the apps that link a library, the linked packages, "Start from" when a scaffold covers a named file, its checks and its test line;
- a section for the workspace's own folders when the issue names a file or folder there, or an area by one of its phrases; then only the apps that hold a named file get sections, and an app the issue names only in passing is mentioned. Files the map lists as context (product docs) are listed without checks;
- a section per framework repo the issue names, read from beside the workspace (`BRIEF_UPSTREAM_ROOT` overrides the map's root);
- the map's practical notes for the kinds of work shown, the `metaphor done` line for the app and workspace sections, and the rules page cut to the kinds shown (with no language, the map's general sections). A path the shown lines name that no checkout has is listed as a stale pointer.

Size and the places shown go to stderr. Exit codes: 0 built (or the map holds), 1 `--check` found problems, 2 not run (no workspace, map, rules page or issue).

| Flag | Effect |
| --- | --- |
| `--app <NAME>` | A place to read: an app (full name or alias), a framework repo, or the workspace's own name; repeat for more. Default: the places the issue names. |
| `--words <WORD>...` | The search words for `--guesses` (default: from the title). |
| `--guesses` | Also list three files `dit code where` ranks for the words, marked as guesses. |
| `--out <FILE>` | Write the page there instead of printing it. |
| `--map <FILE>` | The map (default: `metaphor.brief.json` beside `metaphor.yaml`). |
| `--dit <DIR>`, `--dit-workspace <NAME>` | DIT tracker checkout and registered name. When supplied, the checkout determines the issue status. |
| `--check` | Build no page: hold the map to the rules page and the checkouts (each named table row matches one row, the split marker and named sections exist, worked examples, landmarks and workspace folders exist, every app has a `metaphor.done.json` entry and the same screen flag, hook fields sit on one line, the machines tests load are parsed, and no path the rules page names is gone). |

The map is JSON: `apps` (per app, in section order: `kind`, `ui`, `checks`, `start_from`, `tests`), `aliases`, `rules` (`file`, `split_section`, `split_marker`, `rows_of`, `general_sections`, `tracking_section`, `scaffold_section`), `tests` (per kind), `landmarks`, `screen_check`, `upstream` (`root`, `repos` with `phrases` and `landmarks`), `workspace` (`checks`, `context` globs, `areas` per folder with `phrases`) and `notes` (`text`, optional `kinds`). A `start_from` line is text, shown always, or `{"text", "covers"}`, shown only when a named file matches a glob; `{tests}` in a check line lists the tests found, and the line is left out when there are none.

```
metaphor brief '#409'
metaphor brief '#213' --app webapp --app widget --out /tmp/brief-213.md
metaphor brief --check
```

### `metaphor checkpoint`

Keeps where one long task stands in a page of the workspace's DIT tracker, so an agent whose context fills, or that hands the work to another, loses nothing. The page is the tracker's `checkpoint` document kind, at `docs/checkpoints/<n>-<title>.md`, with the sections Goal, Next step, Done, Decisions, Open questions, Where the work is and Notes for the next agent. Each write is one commit of that page alone in the tracker repository, so whatever else is staged there stays as it was. Exit codes: 0 done, 1 refused or failed (and `show` when the issue has no page).

| Command | Effect |
| --- | --- |
| `start '#N' [--goal "…"]` | Makes the page once (the name comes from the issue's title, through `dit docs new checkpoint`) and sets the goal. |
| `step '#N' "…" --next "…" [--proof "…"]` | Records a finished step with the time and its proof, and sets the next step. |
| `next '#N' "…"` | Changes the next step only. |
| `decide '#N' "…" --why "…"` | Records a decision and why. |
| `ask '#N' "…"`, `answer '#N' <n> "…"` | Records an open question; answers question n. |
| `where '#N' <repo> <path> <branch>` | Records where the work is, one line per repository. |
| `note '#N' "…"` | Leaves a note for the next agent. |
| `show '#N' [--full]` | Prints what the next agent reads first (goal, next step, open questions, recent steps), or the whole page. |

| Flag | Effect |
| --- | --- |
| `--dit <DIR>` | The DIT workspace checkout (default: the project in `metaphor.yaml` whose folder holds `.dit/config.yaml`; in a git worktree of the workspace, the main checkout's copy). |
| `--dit-workspace <NAME>` | The name `dit -W` knows the workspace by (default: that project's name, or the folder's). |

```
metaphor checkpoint start '#408' --goal "Every workspace script runs in Rust"
metaphor checkpoint step '#408' "Ported checkpoint" --proof "30 parity cases identical" --next "Port done"
metaphor checkpoint show '#408'
```

### `metaphor done`

Proves that one tracker issue is finished before an agent says so. An agent's own report is a claim; this checks it against the branches and prints a page of what passes, what is missing and what is not needed. Paste the page into the issue's evidence comment. Exit codes: 0 nothing missing, 1 something missing, 2 the check could not run (no workspace, no map file).

The checks, for each checkout given with `--repo` (default: the current folder):

1. **Committed**: the checkout has no uncommitted or untracked file.
2. **Per-change checks**: each command the map lists for the repository exits 0, run now in its checkout. `{changed_sources}` becomes the changed source files (the command is skipped when there are none) and `{task}` a name for this run (`done<N>`); a repository's `env` is set for its commands and its `after` commands run last (a build-slot release, say).
3. **Users in linking apps**: for a changed TypeScript library file, each app of the workspace whose `package.json` links the library (`link:../<library>`) and imports that file, by its path or by a name it exports through a barrel, runs `linked_user_checks` on the importing files from a checkout of that app **beside** the library's, so the link resolves to the branch.
4. **Risk register**: a changed path that names money, auth, permissions, order or payment state or privacy (`risk_paths`), in a repository listed in `risk_repos`, needs a table row naming the issue in the register, or `--not-risky "<why>"`.
5. **Screenshots**: a repository in `screen_apps` that changed a component, style or message file needs PNGs in `--shots` newer than its last commit, at phone width (≤ `phone_max_width`) and desktop width (≥ `desktop_min_width`).
6. **Checkpoint**: the issue's checkpoint page (see `metaphor checkpoint`) has no open question.
7. **Issue status**: `dit issue show` says `review` or `done`.

| Flag | Effect |
| --- | --- |
| `--repo <DIR>` | A checkout of a changed repository; repeat for each. |
| `--base <REF>` | What the branches are compared to (default `origin/main`). |
| `--shots <DIR>` | The folder of after-screenshots. |
| `--not-risky <WHY>` | Why a risk-path change needs no risk-register line. |
| `--register <FILE>` | The risk register (default: `docs/risk-register.md` in the workspace). |
| `--map <FILE>` | The map of checks (default: `metaphor.done.json` beside `metaphor.yaml`). |
| `--dit <DIR>`, `--dit-workspace <NAME>` | The tracker, as for `metaphor checkpoint`. |
| `--plan` | List the checks, run nothing. |

The map is JSON: `repos` (per repository name: `run`, `env`, `after`), `linked_user_checks` (with `{users}` for the importing files), `risk_paths`, `risk_repos`, `screen_apps`, `screen_suffixes`, `screen_path_words`, `phone_max_width` and `desktop_min_width`.

```
metaphor done '#382' --repo ../wt382/reelay-ui --repo ../wt382/reelay-seller --shots ../shots382
metaphor done '#390' --plan
```

### `metaphor rust inline-tests`

`metaphor rust` groups the checks of a metaphor Rust service that the compiler and clippy do not hold. `inline-tests` fails when a hand-written source file holds an inline test module. Unit tests live in a sibling file, declared from the source file as `#[cfg(test)] #[path = "<stem>_tests.rs"] mod tests;`, so the source file stays short while the tests keep the same private access. The check rejects `#[cfg(test)] mod <name> { .. }`, also behind a nested cfg such as `all(test, ..)` or `any(test, ..)`. A module under `not(test)` is no test module. Comments, strings and char literals are blanked before matching, so text that only looks like a test module does not count. Pass the hand-written files only: generated files are exempt by not being passed. Exit codes: 0 clean, 1 an inline test module, 2 a file could not be read.

| Flag | Effect |
| --- | --- |
| `--see <URL>` | The page each `see:` line points at (env `METAPHOR_RUST_SEE`). |

```
metaphor rust inline-tests src/domain/order.rs src/application/services/pay_service.rs
```

### `metaphor rust boundary`

Holds a metaphor service's hand-written code to two count baselines that may only go down. The NS06 boundary (`scripts/boundary-guard.baseline`): code under `src/domain` and `src/application` may not reach the database (`sqlx`), HTTP (`axum`, `reqwest`), the process environment (`std::env`) or the wall clock (`Utc::now()` and kin), and `src/domain` may not use `anyhow`. The rule ratchets (`scripts/boundary-guard.rules.baseline`): `anyhow` in `src/application`; `src/presentation` naming `crate::infrastructure` or calling `<Name>Repository::new(`; a hand-built `json!({"error": ..})` body or a private `fn error_response..` outside `src/shared/error_response.rs`; an environment read outside `src/bootstrap`, `src/configuration` and `src/main.rs`, and in every folder a read that falls back with `.unwrap_or(..)` and kin (a fallback that panics is a fail-fast); a failure dropped with `.await.ok()`, `.await.unwrap_or_default()` or `.ok()?` unless `// failure-ignored: <why, 15 characters at least>` sits on the statement or the line above; and a file over 500 lines, one row per file whose count is its length.

Comments and string literals are blanked first, so prose that names a crate does not count. Test-only files (`*_tests.rs`, `tests.rs`, `*test_support.rs`) are skipped; generated files are counted but not ratcheted, and their totals are printed. `--files` is the gate's list, `path<TAB>hand|generated<TAB>folder` per file. Exit codes: 0 nothing rose, 1 a count rose, 2 the check could not run (a missing baseline, an unreadable file or list).

| Flag | Effect |
| --- | --- |
| `--files <TSV>` | The files to scan, with their kind and folder (required). |
| `--root <DIR>` | The service root the listed paths and baselines are relative to (default: here). |
| `--baseline <FILE>` / `--rules-baseline <FILE>` | The two baselines (defaults: `scripts/boundary-guard.baseline`, `scripts/boundary-guard.rules.baseline`). |
| `--report` | Print every finding and the totals instead of checking. |
| `--write <FILE> --write-rules <FILE>` | Write the current counts: the NS06 rows to the first file, the rule rows to the second. |
| `--see <URL>` | The page each `see:` line points at (env `METAPHOR_RUST_SEE`). |

```
metaphor rust boundary --files "$work/files.tsv"
metaphor rust boundary --files "$work/files.tsv" --write "$work/boundary.new" --write-rules "$work/rules.new"
```

### `metaphor rust mutants files`

Prints the files a mutation run should mutate, one repository-relative path per line, sorted. A file qualifies when it is under one of the folders, is a `.rs` file, is not test-only (`*_tests.rs`, `tests.rs`, `*test_support.rs`), carries no `Generated by metaphor-schema` banner in its first 15 lines, and matches a glob in `metaphor.codegen.yaml`'s `user_owned:` list. A file under `src/` that the list does not name is generator-owned, and mutating it tests the generator, not the service. In the globs, `*` and `**` both cross `/`. Exit codes: 0 listed, 2 nothing found or `metaphor.codegen.yaml` unreadable.

| Flag | Effect |
| --- | --- |
| `--root <DIR>` | The service root (default: here). |
| `--folders <A,B>` | The folders to list, comma-separated (default: `src/domain`). |

```
metaphor rust mutants files --folders src/domain,src/application
```

### `metaphor rust mutants report`

Turns a cargo-mutants output folder (the one holding `outcomes.json`) into a Markdown report: the totals with the share of tested mutants that were caught, the files with the most survivors, and every survivor by file with its line and mutation. A survivor is a missing or weak test, a follow-up rather than a failed run. Exit codes: 0 printed, 2 the outcomes are missing or not in cargo-mutants' shape.

| Flag | Effect |
| --- | --- |
| `<FOLDER>` | The run's `mutants.out` folder. |
| `--title <TEXT>` | The report's heading (default: `Mutation run`). |
| `--elapsed <TEXT>` | How long the run took, printed under the totals. |
| `--top <N>` | How many files the survivor ranking shows (default: 10). |

```
metaphor rust mutants report target/mutants/out/mutants.out --title "Mutation run $(date +%F)" --elapsed "2h 10m"
```

### `metaphor rust baseline`

Fails when a ratchet file rises against the base branch. A ratchet records how much known debt a repository allows (a clippy count per folder, a list of uncovered error codes, the exceptions in `deny.toml`, the lint levels in `Cargo.toml`); each may only go down, but each is a plain file the same change can edit, so the gate that reads it cannot hold it. This check compares every guarded file with its copy on the base branch and names the file, the measure and both values when anything rose. A value counts as a rise only when it is above both the base and the branch's merge base, so a branch that is only behind is not blamed. Lowering always passes.

The guarded files are listed in `metaphor.baseline.yaml` at the repository root: `guarded:` entries of `path`, `format`, `fix` (what to do when it rises) and `see` (the page that explains it); `base:` (default `origin/main`); `see:` for the check's own failures; and `gate_files:`, whole-path patterns of the files that make up the gate, which the check names whenever a branch changes one. The formats:

| Format | Written as | A rise |
| --- | --- | --- |
| `rows` | `<folder>\t<kind>\t<count>` rows and `<total>=<count>` lines | a higher count (a new row counts from 0); totals that are sums of rows are not compared |
| `lists` | flat YAML: `key: <int>`, `key: []`, or `key:` with `- entry` lines | a higher number or a new entry |
| `deny` | cargo-deny's `deny.toml` | a new entry in an exception list, a looser policy level, a lower `licenses.confidence-threshold` |
| `cargo-lints` | `Cargo.toml` | a `[lints]` entry made looser (`forbid` > `deny` > `warn` > `allow`), or a `forbid` / `deny` removed |

Deleting a guarded file the base holds is a rise. The only escape is a trailer on a commit of the branch, one per raised file: `Baseline-Raise: <file>: <why, 15 characters at least>`. The file then passes, and the raise is printed in a `!!!` banner on every run. Exit codes: 0 nothing rose, 1 a rise, 2 the check could not run (no base branch, an unreadable file, a git failure, a bad config).

| Flag | Effect |
| --- | --- |
| `--root <DIR>` | The repository (default: the git checkout around the current folder). |
| `--config <FILE>` | The list of guarded files (default: `<root>/metaphor.baseline.yaml`). |
| `--rev <COMMIT>` | Check a commit instead of the working tree; a pre-push hook passes each pushed commit. |
| `--candidate <PATH=FILE>` | Check a proposed file in place of a guarded one, and only those given (repeatable). An update step writes its new baseline to a scratch file first and lets this check refuse a rise. |
| `--write` | With `--candidate`, when nothing rose: write each candidate over its guarded file, keeping that file's leading `#` header. |

```
metaphor rust baseline --rev "$local_sha"
metaphor-schema schema spec-guard --update --baseline "$tmp" && \
  metaphor rust baseline --candidate scripts/spec-guard.baseline="$tmp" --write
```

### `metaphor docker` and `metaphor deploy`

Both are passthroughs to the `metaphor-dev` plugin and read `metaphor.deploy.yaml` at the workspace root. They are documented in the [Plugin passthrough](#plugin-passthrough-commands) section below.

- `metaphor docker <up|down|logs|ps|restart|pull|build>` — local docker-compose lifecycle.
- `metaphor deploy <push|rollback|status|logs|migrate|exec>` — remote deployment workflow. `metaphor deploy exec` is the successor to the previous native `metaphor deploy`: it shells out to the workspace's `infra` project (`./deploy.sh` if executable, otherwise `make deploy`). Implements [PLAN.md D-5](DEPLOYMENT.md#d-5-metaphor-deploy).

**Security.** `metaphor deploy exec` runs arbitrary code from the infra project. Only run it in workspaces you trust — cloning a random metaphor workspace and running `deploy exec` executes whatever `deploy.sh` contains, with your shell's privileges.

### `metaphor clean`

Remove stale build-artifact directories across registered projects. Safe by default — the first invocation is always a dry-run that lists what *would* be freed; pass `--apply` to actually delete.

| Flag | Default | Effect |
| --- | --- | --- |
| `--older-than <dur>` | `30d` | Only consider directories whose mtime is older than this. Accepts `h` (hours), `d` (days), `w` (weeks), `m` (30-day months), `y` (365-day years). A bare number is days. **Values below 1 hour are rejected** as a typo-protection. |
| `--projects <a,b>` | all | Limit to the named projects (comma-separated). |
| `--apply` | off | Actually delete. Without this, `clean` is a dry-run. |
| `--json` | off | Emit the report under the standard `{ "version": 1, "data": ... }` envelope. |
| `--quick` | off | Skip per-directory sizing. Fast on huge trees (no recursive stat walk); reported sizes read as 0. |
| `--confirm-over <size>` | — | Refuse `--apply` if total-freed would exceed this (e.g. `10GB`, `500MB`). Bypass with `--yes`. |
| `--yes` | off | Suppress the `--confirm-over` safety gate. Has no effect without `--apply`. |
| `--docker` | off | Also reclaim this workspace's Docker build-cache volumes (see below). Composes with `--apply`, `--confirm-over`, and `--yes`. |
| `--include-running` | off | With `--docker`, also reclaim build-cache volumes currently in use by a running container — by emptying them in place. Without it, in-use volumes are reported but left alone. |

What counts as a "build artifact" is **per project type** — only directory names in the safelist are ever touched. This means a source directory coincidentally named `build/` inside a `webapp` is at risk, but inside a `crate` is not. The safelist:

| Type | Directories removed |
| --- | --- |
| `crate`, `cli-tool` | `target` |
| `backend-service` | `target`, `node_modules`, `dist`, `build`, `__pycache__` |
| `webservice`, `webapp`, `docs-site` | `node_modules`, `dist`, `.next`, `.cache`, `build`, `.nuxt`, `.parcel-cache` |
| `mobileapp` | `build`, `.gradle`, `node_modules`, `Pods`, `DerivedData` |
| `desktopapp` | `target`, `build`, `dist`, `node_modules` |
| `module` | `target`, `node_modules`, `build`, `dist`, `__pycache__` |
| `infra` | `.terraform` |

**mtime vs. atime.** `clean` filters on **modification time** (last build), not access time. Most modern mounts disable atime updates for performance, so atime is unreliable. If a `target/` dir has mtime newer than `--older-than`, it's preserved even if you never actually *use* it.

**Missing mtime = preserve.** If a filesystem doesn't report a modification time, the directory is skipped (never deleted) — the safe default.

**Interaction with VCS.** `clean` is unaware of `.gitignore` and `git status`. If you have **committed** any of these directories to source control (a vendored `dist/`, an intentional `target/` build product), `--apply` deletes them and `git status` will show them as missing on the next check. Uncommitted changes inside these dirs are also gone. When in doubt, run the dry-run first and inspect the output.

**Comparison with other cache commands.** `metaphor clean` reclaims disk from *build artifacts* (compiler output, package caches). For the task-result cache under `.metaphor/cache/`, use [`metaphor cache clear`](#metaphor-cache) instead — they are separate stores with different invalidation semantics.

**Docker build-cache volumes (`--docker`).** The dev stack keeps Rust/Node build artifacts in *named Docker volumes* (e.g. `<project>_cargo_target`), which the host-side sweep above can't see. A runaway `cargo_target` volume is the usual cause of a `No space left on device` that takes Postgres down with it. `--docker` reclaims these, with the same safety posture as the host path: a dry-run by default, `--apply` to actually delete, and `--confirm-over`/`--yes` thresholds honoured.

Scope and safety:

- **Workspace-scoped.** Only volumes labelled with this workspace's own Compose project name(s) are touched — read from the top-level `name:` field of `deployment/compose*.y{a,}ml`. Volumes from other Compose projects on the same daemon are never considered.
- **Build caches only — never data.** Within those projects, only volumes whose short name is on the build-cache safelist are eligible: `cargo_target`, `cargo_registry`, `cargo_git`, `target`, `node_modules`, `gradle_cache`, `build_cache`. Anything else — `pgdata`, `miniodata`, `redisdata`, and any other data volume — is never removed or emptied.
- **Idle vs. in-use.** Idle volumes are removed outright (`docker volume rm`). A volume currently mounted by a running container is *reported but skipped* by default; pass `--include-running` to empty it in place (the container and volume stay, but the cache is wiped and will be rebuilt on the next build).
- **No daemon, no-op.** If Docker isn't running, or the workspace declares no Compose project name, the Docker pass prints a skip notice and the host sweep still completes.

```bash
metaphor clean --docker                      # dry-run: host artifacts + Docker build-cache volumes
metaphor clean --docker --apply              # delete idle build-cache volumes (skip in-use)
metaphor clean --docker --apply --include-running   # also empty in-use caches (forces a rebuild)
```

### `metaphor add <name>`

Register a new project in the workspace manifest without hand-editing YAML.

| Flag | Required | Effect |
| --- | --- | --- |
| `--project-type <type>` | yes | One of the kebab-case [project types](workspace.md#projecttype-enum): `backend-service`, `webservice`, `webapp`, `mobileapp`, `desktopapp`, `module`, `crate`, `cli-tool`, `infra`, `docs-site`. |
| `--path <path>` | yes | Absolute or relative to workspace root. |
| `--remote <url>` | no | Git remote URL. |
| `--ref <ref>` | no | Git ref to pin (tag, branch, or commit hash). Only meaningful with `--remote`. See [workspace.md § ref](workspace.md#ref). |
| `--depends-on <names>` | no | Comma-separated or repeatable list of project names this one depends on. Every name must already exist in the manifest. |
| `--clone` | no | Clone the remote into the project path immediately. Requires `--remote`. Also writes a `metaphor.lock` entry with the resolved commit hash. |

Validation uses the same rules as manifest loading ([workspace.md § depends_on](workspace.md#depends_on)) — duplicate names, unknown deps, and self-deps are rejected.

```bash
# Register a local project
metaphor add billing-api --project-type backend-service --path ./services/billing-api

# Register with remote
metaphor add billing-web --project-type webapp --path ./apps/billing-web \
  --depends-on billing-api,billing-domain \
  --remote git@github.com:acme/billing-web.git

# Register, pin to a tag, and clone in one step
metaphor add backbone-sapiens --project-type module \
  --path ./modules/backbone-sapiens \
  --remote https://github.com/faridlab/backbone-sapiens \
  --ref v1.0.0 --clone
```

`--clone` will error if the target directory already exists. When used, it also creates (or updates) `metaphor.lock` with the resolved commit hash — the project is immediately pinned to a reproducible state.

Comments in a hand-edited `metaphor.yaml` are **not** preserved — `add` round-trips the full manifest through `serde_yaml`.

### `metaphor sync`

Clone or update every remote project to its pinned `ref` — written in `metaphor.yaml`, or derived from a Cargo.lock through [`refs_from`](workspace.md#refs_from). Projects are processed in topological order (dependencies before dependents).

| Flag | Effect |
| --- | --- |
| `--update` | Re-resolve refs even if `metaphor.lock` already has a matching entry. Forces `git fetch` + `git checkout` on every remote project. |
| `--projects <a,b,c>` | Only sync the named projects (comma-separated). Projects without a `remote` are silently skipped. |

For each project with a `remote` URL:

1. **Not yet cloned** (path doesn't exist) → `git clone <remote> <path>`, then `git checkout <ref>` if a ref is pinned.
2. **Already cloned** → if the ref changed or `--update` is set: `git fetch --tags --prune`, then `git checkout <ref>` (or `git pull --ff-only` if no ref is pinned). Otherwise the checkout is moved to the commit `metaphor.lock` records for that ref, fetching it first if the clone lacks it — so pulling a manifest and lock that moved a project to a new tag, then running plain `metaphor sync`, lands on the new tag.
3. **Branch pins are fast-forwarded.** `git fetch` advances `origin/<ref>` but leaves the local branch behind, so after checkout sync runs `git merge --ff-only origin/<ref>` to land on the tip it just fetched. This only applies when `<ref>` names a branch — a tag or raw SHA has no `origin/<ref>`, so those immutable pins never move. A local branch that has diverged from the remote fails with the git stderr rather than being clobbered.
4. The resolved commit hash is recorded in `metaphor.lock`.

A project whose crate the [`refs_from`](workspace.md#modules-are-filled-from-the-crate-not-cloned) Cargo.lock pins from a registry is not cloned: its path is filled from that exact `.crate` (checksum-verified, read-only), and later syncs fail if the files were changed. `--update` restores them.

Projects without a `remote` are ignored, and so is a working clone (`pin: false`), which sync leaves to [`metaphor pull`](#metaphor-pull). If no remote projects exist, sync prints "No projects with a remote to sync." and exits 0.

Git output is captured — on success only the commit hash is shown; on failure the full git stderr is included in the error.

```bash
# First time: clone all remote modules
metaphor sync

# After bumping a ref in metaphor.yaml
metaphor sync --update

# Sync only one module
metaphor sync --projects backbone-sapiens
```

#### `metaphor.lock`

After every sync, `metaphor.lock` is written to the workspace root. It records the exact commit each remote project resolved to:

```yaml
version: 1
projects:
  - name: backbone-sapiens
    ref: v1.0.0
    resolved: a1b2c3d4e5f6789012345678901234567890abcd
  - name: backbone-bucket
    resolved: deadbeef0123456789abcdef0123456789abcdef
```

- `ref` — the value from `metaphor.yaml` at sync time (omitted if HEAD was used).
- `resolved` — the full 40-character commit hash.

**Check `metaphor.lock` into version control.** Team members running `metaphor sync` will get the same commits. Running `metaphor sync --update` refreshes the lock. This is analogous to `Cargo.lock` or `package-lock.json`.

---

## Running across many projects

Every passthrough command accepts the same `RunFlags` block. Without any of these flags, the command behaves as before (single invocation, inherited stdio, no cwd change).

| Flag | Effect |
| --- | --- |
| `--all` | Run the plugin once per registered project. Topological order (deps first). |
| `--projects <a,b,c>` | Run only across the named projects (comma-separated). Topological order within the selection. Mutually exclusive with `--all` and `--affected`. |
| `--affected` | Run only on projects whose files changed (via `git diff`) plus their transitive dependents. See below. |
| `--base <ref>` | Base ref for `--affected`. Default: `main`. |
| `--head <ref>` | Head ref for `--affected`. Default: `HEAD`. |
| `--parallel <N>` | Max concurrent plugin invocations. Default: `1` (sequential). |
| `--continue-on-error` | Keep going on project failures; exit non-zero at the end with a summary. Without this, execution stops at the first failure. |
| `--no-cache` | Bypass the task result cache (neither read nor write). |


### `metaphor pull`

Clone or fast-forward every **working clone** of the workspace: a project with a `remote` and `pin: false` — an app, or a module developed in place. A new machine needs only the workspace repository:

```bash
git clone git@github.com:acme/acme-workspace.git
cd acme-workspace
metaphor sync     # pinned projects and modules filled from released crates
metaphor pull     # every working clone
```

| Flag | Effect |
| --- | --- |
| `--projects <a,b,c>` | Only these projects (comma-separated). An unknown name is an error. |
| `--parallel <n>` | How many repositories to work on at once (default 4). |
| `--dry-run` | Report what would happen from local state; fetch and write nothing. |
| `--json` | Print the outcome as one JSON array (`name`, `path`, `action`, `detail`). |

For each working clone:

| State | What pull does | Reported as |
| --- | --- | --- |
| Path missing | `git clone` (onto its `ref` when the manifest names one) | `cloned` |
| Uncommitted changes to tracked files | nothing | `dirty` |
| Detached HEAD, or a branch with no upstream | `git fetch` only | `fetched` |
| Behind its upstream, no local commits | `git fetch`, `git merge --ff-only` | `updated` |
| Local and upstream commits both | nothing (merge or rebase by hand) | `diverged` |
| Nothing new | `git fetch` | `up-to-date` |

Pull never writes `metaphor.lock` and never prompts for credentials: a repository that needs them fails and says so. It exits non-zero only when a repository failed; dirty, diverged and detached clones are listed and left as they were.

Mark a project as a working clone in `metaphor.yaml`:

```yaml
- name: acme-service
  type: backend-service
  path: apps/acme-service
  remote: git@github.com:acme/acme-service.git
  pin: false
```

### Examples

```bash
metaphor lint --all
metaphor test --projects=billing-api,billing-web
metaphor lint --affected --base=origin/main
metaphor lint --all --parallel=4 --continue-on-error

# Plugin-specific args go after --
metaphor lint --all -- --strict
metaphor test --projects=api -- --filter unit
```

### How it works

- Each project is spawned in its own working directory (`current_dir = Project::resolved_path`). Plugins don't need any new flags to learn which project they're running for — they just use `$PWD`.
- Output is buffered per project and printed under a `== <project> ==` header so parallel runs stay readable.
- Sequential (default) mode stops at the first failure unless `--continue-on-error` is set. Parallel mode always runs every scheduled job to completion and reports failures at the end.

### `--affected`: git semantics

`--affected` requires a git workspace. It runs:

```
git diff --name-only <base>..<head>
```

**Two-dot range (`..`)**, not three-dot. `base..head` lists commits reachable from `head` but not from `base`, which matches Nx's `nx affected` convention. Using two-dot means the affected set doesn't shift when `base` moves (e.g. after a `git fetch`).

Metaphor then maps each changed file to the project with the longest matching `path` prefix and closes that set under **reverse-dependency edges** — so touching a shared module also selects everything that depends on it.

**Only tracked files count.** A newly-created, never-`git add`ed file does not mark its project as affected. This matches Nx's behavior.

Failure modes:
- `failed to invoke \`git diff\`` — git not installed, or not a git repo.
- `\`git diff <base>..<head>\` failed` — ref doesn't exist, or worktree is corrupt.

There is no silent fallback to `--all` — a missing base ref is always an error.

### Interaction with the manifest

- **Single-shot** plugin commands (no `--all` / `--projects` / `--affected`) do not require `metaphor.yaml`. They just spawn the plugin from whatever cwd you're in.
- **Multi-project** commands require a manifest — `find_and_load` walks up from cwd looking for `metaphor.yaml`. No manifest → clear error.
- `--parallel`, `--continue-on-error`, and `--no-cache` are all rejected without a selector flag (`--all` / `--projects` / `--affected`) so typos don't silently behave as single-shot.

### Task-result cache

Multi-project runs cache successful results at `<workspace_root>/.metaphor/cache/`. On a cache hit, the stored stdout/stderr is replayed and the recorded exit code is returned — the plugin is not spawned at all. The `== <project> == (cached)` header tells you a replay happened.

**Cache key** = `blake3(plugin-binary-path || plugin --version || argv || project-name || project-tree-hash)`. Any change to the plugin binary it points to, the plugin's self-reported version, the forwarded args, or any file under the project (except `.git/`, `target/`, `node_modules/`, `dist/`, `build/`, `.next/`, `.venv/`, `__pycache__/`, `.metaphor/`) invalidates the entry.

**What's cached:** only runs that exited 0. Failures always re-run so a flaky test doesn't get stuck "red".

**What isn't cached:** single-shot plugin invocations (they inherit stdio, which the cache can't replay losslessly). Cross-project side effects (writing to shared infra) — if a plugin mutates state outside its project tree, a cache hit won't re-apply the mutation.

**Security note.** Cache entries store the recorded stdout and stderr of successful runs *verbatim* — including any tokens, passwords, or URLs a plugin may have printed. Treat `.metaphor/cache/` like CI log artifacts: don't commit it, don't share it, scrub it if a plugin leaks secrets. `.metaphor/` should be in your `.gitignore`.

**Known limitation — ignore list is fixed.** The tree-hash skips a hard-coded set of directories (`.git/`, `target/`, `node_modules/`, `dist/`, `build/`, `.next/`, `.venv/`, `__pycache__/`, `.metaphor/`). There is no `.metaphorignore` or `.gitignore` integration yet. Files outside those dirs contribute to the hash even if your VCS would ignore them. If this bites you, `metaphor cache clear` + restructuring the project is the workaround until richer ignore rules land.

Bypass or manage the cache with `--no-cache`, [`metaphor cache clear`](#metaphor-cache), or [`metaphor cache stats`](#metaphor-cache).

---

## Plugin passthrough commands

Each subcommand forwards its arguments verbatim to a plugin binary. Pass `--help` through to see the plugin's own help, e.g. `metaphor schema --help`.

### Mapping table

| `metaphor` command | Plugin binary | Forwarded as |
| --- | --- | --- |
| `metaphor schema <args…>` | `metaphor-schema` | `metaphor-schema <args…>` (raw passthrough — no subcommand prefix) |
| `metaphor webapp <args…>` | `metaphor-schema` | `metaphor-schema generate:webapp <args…>` |
| `metaphor make <args…>` | `metaphor-codegen` | `metaphor-codegen make <args…>` |
| `metaphor module <args…>` | `metaphor-codegen` | `metaphor-codegen module <args…>` |
| `metaphor apps <args…>` | `metaphor-codegen` | `metaphor-codegen apps <args…>` |
| `metaphor proto <args…>` | `metaphor-codegen` | `metaphor-codegen proto <args…>` |
| `metaphor migration <args…>` | `metaphor-codegen` | `metaphor-codegen migration <args…>` |
| `metaphor seed <args…>` | `metaphor-codegen` | `metaphor-codegen seed <args…>` |
| `metaphor dev <args…>` | `metaphor-dev` | `metaphor-dev dev <args…>` |
| `metaphor lint <args…>` | `metaphor-dev` | `metaphor-dev lint <args…>` |
| `metaphor test <args…>` | `metaphor-dev` | `metaphor-dev test <args…>` |
| `metaphor docs <args…>` | `metaphor-dev` | `metaphor-dev docs <args…>` |
| `metaphor config <args…>` | `metaphor-dev` | `metaphor-dev config <args…>` |
| `metaphor jobs <args…>` | `metaphor-dev` | `metaphor-dev jobs <args…>` |
| `metaphor docker <args…>` | `metaphor-dev` | `metaphor-dev docker <args…>` |
| `metaphor deploy <args…>` | `metaphor-dev` | `metaphor-dev deploy <args…>` |
| `metaphor agent <args…>` | `metaphor-agent` | `metaphor-agent agent <args…>` |
| `metaphor orcargo <args…>` | `orcargo` | `orcargo <args…>` (raw passthrough — no subcommand prefix) |
| `metaphor factory <args…>` | `metaphor-factory` | `metaphor-factory <args…>` |

All passthrough commands accept `--` and hyphen-prefixed arguments without `metaphor` itself trying to interpret them (`trailing_var_arg = true`, `allow_hyphen_values = true`).

### `metaphor schema <args…>`

Schema parsing and code generation. **Raw passthrough** — what you type after `schema` is what `metaphor-schema` receives. Run `metaphor schema --help` for the plugin's own command list.

### `metaphor webapp <args…>`

Webapp code generation. Forwards to `metaphor-schema generate:webapp <args…>`. The `generate:webapp` prefix is added automatically; you only supply the rest.

### `metaphor make <args…>`

Laravel-style scaffolding (`make:*`). Forwards to `metaphor-codegen make <args…>`.

### `metaphor module <args…>`

Module-level scaffolding inside a project. Forwards to `metaphor-codegen module <args…>`.

### `metaphor apps <args…>`

Application-level scaffolding. Forwards to `metaphor-codegen apps <args…>`.

### `metaphor proto <args…>`

Protocol buffer operations (buf / tonic). Forwards to `metaphor-codegen proto <args…>`.

### `metaphor migration <args…>`

Database migrations. Forwards to `metaphor-codegen migration <args…>`.

### `metaphor seed <args…>`

Database seeding. Forwards to `metaphor-codegen seed <args…>`.

### `metaphor dev <args…>`

Development workflow (run, watch, hot reload). Forwards to `metaphor-dev dev <args…>`.

### `metaphor lint <args…>`

Code quality and linting. Forwards to `metaphor-dev lint <args…>`.

### `metaphor test <args…>`

Test generation and execution. Forwards to `metaphor-dev test <args…>`.

### `metaphor docs <args…>`

Documentation generation. Forwards to `metaphor-dev docs <args…>`.

### `metaphor config <args…>`

Configuration validation and management. Forwards to `metaphor-dev config <args…>`.

### `metaphor jobs <args…>`

Job scheduling. Forwards to `metaphor-dev jobs <args…>`.

### `metaphor docker <args…>`

Local docker-compose lifecycle. Forwards to `metaphor-dev docker <args…>`. Subcommands: `up`, `down`, `logs`, `ps`, `restart`, `pull`, `build`. Reads `metaphor.deploy.yaml` at the workspace root.

### `metaphor deploy <args…>`

Remote deployment. Forwards to `metaphor-dev deploy <args…>`. Subcommands: `push`, `rollback`, `status`, `logs`, `migrate`, `exec`. Most subcommands read `metaphor.deploy.yaml`; `deploy exec` shells out to the workspace's `infra` project (`./deploy.sh` if executable, otherwise `make deploy`). Run `metaphor deploy --help` for the full plugin surface.

### `metaphor agent <args…>`

Install Claude Code skills and subagents into a project's `.claude/` directory. Forwards to `metaphor-agent agent <args…>`. Run `metaphor agent --help` for the plugin's own command list.

### `metaphor orcargo <args…>`

Check, show, update and roll back a Docker Compose stack, on this machine or on the server where it runs. **Raw passthrough** to [`orcargo`](https://github.com/faridlab/orcargo), which finds `orcargo.yaml` in the current folder, its `deployment/` folder, or the same in a folder above. Subcommands: `check`, `status`, `history`, `update`, `rollback`. It takes no `--all` / `--projects` / `--affected`: a stack belongs to the workspace, and a cached answer would show an old status. Scripts that need Orcargo's own exit codes (1: something to fix, 2: could not run) call `orcargo` directly.

---

### `metaphor factory <args…>`

Run the installed Metaphor Factory CLI in the current workspace. For example, use `metaphor factory --help` for Factory's command list or `metaphor factory plan --policy policy.json` to inspect a policy. The Factory console owns interactive cancellation on Unix.

## Plugin discovery

Plugin binaries are resolved at invocation time:

1. If `METAPHOR_PLUGIN_BIN_DIR` is set, look for `<dir>/<binary-name>` and use it if it exists.
2. Otherwise the first executable `<binary-name>` on `$PATH`.
3. Otherwise `~/.metaphor/bin/<binary-name>` (where `metaphor plugin add` installs by default).
4. If none is found, the bare name is spawned, so the error names the missing plugin.

See [plugins.md](plugins.md) for setup, troubleshooting, and the contract each plugin must implement.

## Notes on argument parsing

- Plugin commands use clap's `trailing_var_arg = true` and `allow_external_subcommands = true`. The CLI does no validation on the forwarded args — the plugin owns its own argument schema.
- The `--verbose` flag is global and is consumed before the plugin args are forwarded. It does **not** propagate to the plugin process. If you need the plugin to be verbose, pass its own verbose flag (e.g. `metaphor schema -- -v build`).
