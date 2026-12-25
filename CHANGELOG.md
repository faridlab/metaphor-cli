# Changelog

All notable changes to `metaphor-cli` are documented here.

The format is loosely based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this crate adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `metaphor mobydock <args…>` forwards to [`mobydock`](https://github.com/faridlab/mobydock), which checks, shows, updates and rolls back a Docker Compose stack. `metaphor plugins`, `metaphor plugin add` and `metaphor doctor` know it too; doctor warns while it is not installed.

## [0.18.0] - 2026-12-17

### Added

- `metaphor doctor` has an **AI consistency** group. It lists which pieces of the AI-consistency setup the workspace root lacks (the `## AI consistency` section of `CLAUDE.md`, `docs/agent/rules.md`, the `guard.sh` script and its hook in `.claude/settings.json`, the `commit-msg` and `pre-push` git hooks and `core.hooksPath`, `docs/risk-register.md`, `docs/chaos/README.md`), each as a warning with its fix, and names `faridlab/metaphor-workspace` as the template to copy them from, so workspaces made before the setup existed can be caught up.

## [0.17.1] - 2026-12-17

### Fixed

- `metaphor brief`: an app named only by a short alias in the issue title (such as "console" in "behind the console gate") no longer takes the whole brief. The apps holding the files and rules the issue names are now shown beside it; an app named in full still keeps the brief to itself.

## [0.17.0] - 2026-12-16

### Added

- `metaphor brief '#N'`: one short page per tracker issue for an AI agent to read before it starts: the issue and its fresh status, the files it names per app (and in the workspace's own folders, and in framework repos it names), their spec rules, users one step out and tests, the checks before merge, practical notes and the rules-page sections that apply. Workspace knowledge lives in `metaphor.brief.json`; `--check` holds that map to the rules page and the checkouts. Ported from a workspace script, with these changes: the header's note is printed instead of a placeholder; a status of `backlog` or `todo` says to claim the issue; paths of any kind (a Python service, a shell script, a folder) are found outside the apps, and work there shows only the sections it touches; "Start from" appears only when a scaffold covers a named file; check lines that point at a test list are left out when none was found; stale paths in the shown lines are reported.

## [0.16.0] - 2026-12-16

### Added

- `metaphor rust mutants files`: prints the hand-written, non-test `.rs` files of a service's pure folders (`--folders`, default `src/domain`), the input of a cargo-mutants run; generated files (a schema banner, or not listed under `user_owned:` in `metaphor.codegen.yaml`) are left out.
- `metaphor rust mutants report <mutants.out>`: a Markdown report of a cargo-mutants run, with totals, the files with the most survivors and every survivor by file (`--title`, `--elapsed`, `--top`).

## [0.15.0] - 2026-12-16

### Added

- `metaphor rust boundary --files <tsv>`: holds a metaphor service's hand-written code to the NS06 boundary baseline (no sqlx, axum, reqwest, `std::env` or wall clock in `src/domain` / `src/application`, no anyhow in `src/domain`) and the rule-ratchet baseline (anyhow in `src/application`, presentation building adapters, hand-built error bodies, environment reads and silent defaults, dropped failures without a stated reason, files over 500 lines). `--report` lists every finding; `--write` / `--write-rules` rewrite both baselines.

## [0.14.0] - 2026-12-16

### Added

- `metaphor rust baseline`: fails when a ratchet file (rows of counts, flat YAML lists, `deny.toml`, `Cargo.toml` lints) rises against the base branch and its merge base. The files, their fixes and the gate's own files are listed in `metaphor.baseline.yaml`; a `Baseline-Raise: <file>: <why>` trailer is the only escape. `--candidate <path>=<file>` checks a proposed baseline and `--write` puts it in place when nothing rose.

## [0.13.0] - 2026-12-16

### Added

- `metaphor rust inline-tests <files>`: fails when a hand-written Rust file holds an inline test module (`#[cfg(test)] mod x { .. }`, also behind `all(test, ..)` / `any(test, ..)`); unit tests belong in a sibling `<stem>_tests.rs` declared with `#[path]`. The first check of the `metaphor rust` group.

## [0.12.0] - 2026-12-16

### Added

- `metaphor checkpoint start | step | next | decide | ask | answer | where | note | show`: a resumable progress page per task in the workspace's DIT tracker (the `checkpoint` document kind), so long work passes between agents without loss. Each write is one commit of that page alone.
- `metaphor done '#N'`: proves a tracker issue is finished. It checks that each branch is committed, runs the per-change checks of each repository from a JSON map (`metaphor.done.json`), runs the checks of the apps that link a changed TypeScript library file and import it, and looks for a risk-register line for risky paths, for phone and desktop screenshots of screen changes, for open checkpoint questions and for the issue's status.

## [0.11.0] - 2026-12-16

### Added

- `metaphor shell check | update | guard`: shell hygiene for a repository's scripts.
  - shellcheck against a per-file ratchet baseline. `update` lowers it; `guard` makes sure no count rose against `origin/main`.
  - Strict mode, with a `# strict-mode-ok: <reason>` escape.
  - No bare `localhost` in a database URL or health check, with a `localhost-ok: <reason>` escape.
  - Every `shellcheck disable` carries a reason.

## [0.10.0] - 2026-12-16

### Added

- `metaphor env contract`: checks that the compose files, their `.env.*.example` files and the env vars each backend service reads agree. An empty `${VAR:-}` default fails unless it is allowlisted with a reason, and a variable allowlisted as `required` must be set for real in every stack. Stale allowlist entries also fail. The command takes `--root`, `--deployment`, `--service` (repeatable), `--allowlist`, `--see` and `--quiet`, and exits with 0 (clean), 1 (findings) or 2 (could not run).

## [0.9.0] - 2026-12-16

### Added

- **`metaphor hooks check`** reports the repositories of a workspace whose git hooks do not run:
  the workspace itself and each working clone in `metaphor.yaml` that is checked out (a
  project that is not a pinned module or crate). A repository fails when `core.hooksPath` is not
  its `.githooks` folder, the folder has no `pre-push` hook, or a hook git runs by name is not
  executable; each failure comes with its fix. `--quiet`, `--json` and `--path <dir>`. From a
  linked worktree it checks the main checkout. `metaphor doctor` reports the same as warnings
  under **git hooks**. It replaces the Reelay workspace's `scripts/check-hooks.py`, with the
  same lines on the Reelay workspace and on a workspace planted with every failure.
- **`git_hooks: exempt: <reason>`** on a project in `metaphor.yaml`: a repository that carries no
  hooks on purpose is listed with that reason and never fails the check.

## [0.8.0] - 2026-12-16

### Added

- **`metaphor commit-guard`** refuses planning shorthand and AI attribution in commit messages
  and in the comments a change adds (rust-rules NS08): wave and pass labels, plan phase names,
  spec ids standing alone, test-matrix scores, council references, plan item numbers, AI
  attribution lines and `Co-Authored-By` trailers. Modes: `commit-msg <file>` and
  `pre-push [<remote>]` for the git hooks, `added-comments <range>`, and `history -n <count>`
  for an audit. `--see <url>` (or `METAPHOR_COMMIT_GUARD_SEE`) names the page each fix points
  at. A comment may opt out with `commit-guard:allow <reason>`. When git or a file cannot be
  read it lets the action through. It replaces the Reelay workspace's `scripts/commit-guard.py`;
  its findings match that script's line for line on the history of every Reelay repo
  (7,297 commits) and on a planted corpus of about 7,000 findings.

## [0.7.1] - 2026-12-05

### Fixed

- **`metaphor pull` works on a fresh clone of a consumer workspace** whose module versions come from
  an app's `Cargo.lock` (`refs_from`) that is not cloned yet. It clones the apps first, leaves the
  modules to `metaphor sync`, and says to run `sync` next. Before, both `pull` and `sync` stopped with
  an error on the missing lock, so a new developer could not get started.
- **`metaphor sync` names the command that fixes a missing `refs_from` lock** (`metaphor pull`), and
  **`metaphor doctor` names the right command for a missing project** (`pull` for an app, `sync`
  for a module) instead of telling the developer to clone it into place.

## [0.7.0] — 2026-10-17

### Added

- **`metaphor doctor` checks container images.** It reads every compose file at the workspace
  root, in `deployment/`, and in each project and its `deployment/`, and fails on an image that
  should not come back: a floating tag (`:latest`, or no tag at all), `redis:7` (Redis 7.4+ is
  not open source), any MinIO server or `mc` image (no longer published or maintained),
  MailHog, Promtail (end of life), and `node:20` (end of life). Each failure names the file, the
  service and the replacement. An interpolated tag such as `:${SERVICE_TAG}` counts as pinned.

## [0.6.1] — 2026-10-13

### Changed

- The npm packages moved from the `@metaphor` scope to **`@metaphora`**, because the `@metaphor`
  name on npm is registered to an unrelated account and could never be published under.
  `install.sh` and the `metaphor ui` install hint now install `@metaphora/metaphor-ui`
  (first published as 0.2.0), so a fresh machine gets the interactive UI again. The binary
  name stays `metaphor-ui`; only the npm package name changed. The npm wrapper's version now
  tracks the CLI's so its installer downloads the matching GitHub release.

## [0.6.0] — 2026-10-12

### Added

- **`metaphor pull`** brings every working clone of a workspace up to date in one command, so a
  new machine needs only the workspace repository and `metaphor pull` instead of cloning each app
  and module by hand. A working clone is a project with a `remote` and `pin: false`: one whose
  path is missing is cloned (on its `ref` when the manifest names one); a clean clone is fetched
  and fast-forwarded to its upstream. A clone with uncommitted changes to tracked files, a branch
  that has diverged from its upstream, a detached HEAD or a branch without an upstream is left as
  it is and listed. Four repositories at a time (`--parallel N`); `--projects a,b` narrows it;
  `--dry-run` reports from local state with nothing fetched or written; `--json` prints the
  outcome. It never writes `metaphor.lock`, and never prompts for credentials (a repository that
  needs them fails and says so).
- **`pin` on a project** (default `true`). `pin: false` marks a working clone: `metaphor sync`
  leaves it to `metaphor pull` instead of pinning it to the lock, where checking out the recorded
  commit would rewind a clone being worked in onto a detached HEAD. Pinned projects sync exactly
  as before.

### Fixed

- `--json` output no longer starts with the banner, so it parses as one JSON document
  (`graph`, `info`, `show`, `plugin list`, `pull` and the rest).

## [0.5.0] — 2026-10-02

### Changed

- **Modules are filled from the crate, not cloned.** When the `refs_from` Cargo.lock pins a
  project's crate from a registry, `metaphor sync` fills the project's path from that exact
  `.crate` instead of cloning the repository: taken from Cargo's download cache (`cargo fetch
  --locked` runs once in the consumer when it is missing), checked against the lock's SHA-256,
  and unpacked with every file read-only. `metaphor.lock` records the commit the crate was
  published from, which is the release tag's commit, so switching a workspace leaves the lock
  unchanged. The `modules/<name>/` layout stays, so migration and seed runners and
  `schema generate:webapp --schema-dir modules/<name>/schema` read the same files, now
  byte-for-byte the release that is compiled.
- A later sync verifies the directory against the `.crate` and fails, naming the files, when one
  was edited, removed or added; `metaphor sync --update` restores the release. A git clone is
  replaced only when it has no uncommitted changes. Apps and modules under a local path override
  are still git clones.

## [0.4.0] — 2026-10-02

### Added

- **`refs_from` in `metaphor.yaml`** (manifest `version: 2`). When the modules are compiled from a
  registry, the consumer's `Cargo.lock` already says which version of each module is built.
  `refs_from: { cargo_lock: <path> }` makes it the only place that version is written: a project
  without `ref:` syncs to the release tag (`tag`, default `v{version}`) of the version the lock
  carries for its crate, so the clone's migrations and schema match the compiled code. A project
  names its package with `crate:` when it differs from the project name. Upgrading a module is
  `cargo update` followed by `metaphor sync`. `metaphor list` / `metaphor show` mark derived refs.
- Resolution refuses rather than guesses: a `ref:` that disagrees with the locked version, a crate
  locked at more than one version, and a `module` / `crate` project the lock does not carry.
- Manifest version 2 is required for `refs_from`, so a CLI older than 0.4.0 rejects the manifest
  (`unsupported metaphor.yaml version: 2`) instead of ignoring the key and syncing every ref-less
  module to its remote HEAD. Version 1 manifests load unchanged.

### Fixed

- **`metaphor sync` honours a pulled lock.** When `metaphor.lock` already records a project at the
  manifest's ref, sync now moves the checkout to the recorded commit, fetching it first if the
  clone lacks it. Before, pulling a manifest and lock that moved projects to new tags and running
  plain `metaphor sync` left every existing clone on its old tag, reported `ok`, and rewrote the
  lock with the stale commits. A fresh clone of a branch-pinned project likewise landed on the
  branch tip instead of the locked commit. A locked commit the remote no longer has now fails and
  points at `metaphor sync --update`.

## [0.2.2] — 2026-09-10

### Added

- **`metaphor chaos`** — a passthrough to the metaphor-dev plugin that runs the
  workspace's fault-injection kit (`deployment/chaos/run.sh`) as a first-class
  command, so the post-change chaos gate has a single obvious entry point:
  `metaphor chaos list`, `metaphor chaos --dry-run all`, `metaphor chaos
  <experiment>`, `metaphor chaos --full all`. Every argument is forwarded
  verbatim; the bash driver remains the single source of truth for the
  catalog, flags, and exit-code semantics (`0` pass / `1` fail / `2` skip).

## [0.2.1] — 2026-07-17

### Added

- **`metaphor init <name>` now scaffolds a real workspace from the
  `metaphor-workspace` template** instead of only writing an empty manifest —
  the workspace analogue of how `module create` clones `backbone-module`. It
  shallow-clones the template into `./<name>`, drops the template's `.git` (a
  fresh workspace, not a fork), replaces the `__project__` / `__PROJECT__`
  placeholders throughout every text file with the workspace name, writes a
  product README in place of the template's usage guide, and re-inits git.
  - `--template <URL>` overrides the template repo. The default is SSH
    (`git@github.com:faridlab/metaphor-workspace.git`) because the template is
    private; pass an HTTPS URL for a public fork.
  - `--bare`, or `metaphor init` with no name, keeps the original behavior:
    write an empty `metaphor.yaml` in the current directory.
  - Refuses to clone over an existing `./<name>`.

  See [docs/cli-reference.md § `metaphor init`](docs/cli-reference.md#metaphor-init).

### Fixed

- **`metaphor sync --update` now actually advances a branch-pinned project.**
  `git fetch` moves the remote-tracking ref (`origin/<branch>`) but leaves the
  local branch behind, so the subsequent `git checkout <branch>` landed on the
  *stale* local branch and sync re-recorded the old SHA in `metaphor.lock` —
  fetching the new tip and then ignoring it. Sync now fast-forwards the local
  branch to `origin/<branch>` after checkout. Tag- and SHA-pinned projects have
  no `origin/<ref>`, so they are untouched and immutable pins stay put; a local
  branch that has diverged from the remote fails loudly rather than being
  clobbered. See [`cmd_sync`](crates/metaphor-cli/src/cmd_sync.rs).

## [0.2.0] — 2026-06-07

### Added

- **`metaphor clean --docker` — reclaim the dev stack's Docker build-cache
  volumes.** The dev stack keeps Rust/Node build artifacts in *named Docker
  volumes* (e.g. `<project>_cargo_target`) that the host-side `clean` sweep
  can't see — a runaway one is the usual cause of a `No space left on device`
  that takes Postgres down with it. `--docker` extends `clean` to those volumes
  with the same safety posture as the host path: dry-run by default, `--apply`
  to delete, and `--confirm-over`/`--yes` thresholds honoured. Scope and safety:
  - **Workspace-scoped.** Only volumes labelled with this workspace's own
    Compose project name(s) are considered — read from the top-level `name:`
    field of `deployment/compose*.y{a,}ml`. Other Compose projects on the same
    daemon are never touched.
  - **Build caches only — never data.** Within those projects, only volumes
    whose short name is on the safelist are eligible (`cargo_target`,
    `cargo_registry`, `cargo_git`, `target`, `node_modules`, `gradle_cache`,
    `build_cache`). Data volumes — `pgdata`, `miniodata`, `redisdata`, etc. —
    are never removed or emptied.
  - **Idle vs. in-use.** Idle volumes are removed outright; a volume mounted by
    a running container is reported but skipped unless `--include-running` is
    passed, which empties it in place (the container and volume stay, the cache
    is rebuilt on the next build).
  - **No daemon, no-op.** If Docker isn't running, or the workspace declares no
    Compose project name, the Docker pass prints a skip notice and the host
    sweep still completes.

  New `--docker` and `--include-running` flags on `metaphor clean`. See
  [`cmd_clean`](crates/metaphor-cli/src/cmd_clean.rs) and
  [docs/cli-reference.md § `metaphor clean`](docs/cli-reference.md#metaphor-clean).

## [0.1.9] — 2026-04-25

### Changed

- **`metaphor deploy` now delegates to the `metaphor-dev` `docker`/`deploy`
  passthrough** instead of carrying a native deploy implementation. See
  [docs/cli-reference.md](docs/cli-reference.md).

---

Older versions are not retroactively chronicled — see `git log` for
pre-0.1.9 history.
