//! Metaphor CLI — orchestrate independent project repos.
//!
//! Metaphor is a meta-CLI that manages a workspace of standalone project repos
//! and helps them work together. Each project keeps its own git history;
//! Metaphor coordinates scaffolding, code generation, and runtime wiring.
//!
//! All commands delegate to plugin binaries via subprocess:
//!   - `metaphor-schema`  — schema, webapp
//!   - `metaphor-codegen` — make, module, apps, proto, migration, seed
//!   - `metaphor-dev`     — dev, lint, test, docs, config, jobs
//!   - `metaphor-agent`   — agent (Claude Code skills & subagents)

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use colored::*;
use std::path::{Path, PathBuf};

mod affected;
mod ai_consistency;
mod cache;
#[cfg(test)]
mod cli_reference_tests;
mod cmd_add;
mod cmd_build;
mod cmd_clean;
mod cmd_commit_guard;
mod commit_guard;
mod cmd_compose;
mod cmd_doctor;
mod compose_images;
mod cmd_env;
mod cmd_env_contract;
mod env_contract;
mod cmd_hooks;
mod cmd_info;
mod cmd_shell;
mod baseline_guard;
mod baseline_measure;
mod boundary;
mod boundary_check;
mod mutants;
mod cmd_rust;
mod inline_tests;
mod cmd_brief;
mod brief_check;
mod brief_files;
mod brief_part;
mod brief_map;
mod brief_page;
mod brief_read;
mod brief_spec;
mod brief_text;
mod brief_workspace;
mod cmd_checkpoint;
mod cmd_done;
mod done_check;
mod linked_users;
mod checkpoint;
mod dit_tracker;
mod shell_hygiene;
mod cmd_plugin_add;
mod cmd_plugins;
mod cmd_pull;
mod cmd_sync;
mod cmd_ui;
mod crate_source;
mod git_hooks;
mod graph;
mod manifest;
mod overview;
mod plugin_env;
mod repl;
mod run_many;

#[derive(Parser)]
#[command(
    name = "metaphor",
    version,
    about = "Orchestrate independent project repos",
    long_about = "Metaphor is a meta-CLI that manages a workspace of standalone project repos\n\
                  and helps them work together. Each project keeps its own git history;\n\
                  Metaphor coordinates scaffolding, code generation, and runtime wiring."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,

    /// Enable verbose output
    #[arg(short, long, global = true)]
    pub verbose: bool,
}

#[derive(Subcommand)]
pub enum Command {
    /// Initialize a new metaphor workspace — clones the workspace template (or `--bare` for an empty manifest)
    Init {
        /// New workspace directory to create (clones the template into ./NAME). Omit to init the current dir.
        name: Option<String>,
        /// Template repo to clone (default: the metaphor-workspace template)
        #[arg(long, value_name = "URL")]
        template: Option<String>,
        /// Just write an empty metaphor.yaml (no clone) — the original behavior
        #[arg(long)]
        bare: bool,
    },

    /// List projects registered in the current workspace
    List,

    /// Print the project dependency graph
    Graph {
        /// Emit machine-readable JSON instead of a text tree
        #[arg(long)]
        json: bool,

        /// Show only the subgraph reachable from this project
        #[arg(long, value_name = "NAME")]
        focus: Option<String>,
    },

    /// Inspect registered projects (JSON-friendly alternative to `list`)
    #[command(subcommand)]
    Show(ShowCommand),

    /// Summarize the workspace + which project cwd is inside
    Info {
        #[arg(long)]
        json: bool,
    },

    /// Run diagnostic checks against the workspace (paths, plugins, tools, conventions)
    Doctor {
        #[arg(long)]
        json: bool,
    },

    /// Git hooks: check that the workspace and each working clone run theirs
    #[command(subcommand)]
    Hooks(cmd_hooks::HooksCommand),

    /// Shell scripts: shellcheck with a ratchet baseline, strict mode, loopback addresses
    #[command(subcommand)]
    Shell(cmd_shell::ShellCommand),

    /// Checks of a metaphor Rust service that the compiler and clippy do not hold
    #[command(subcommand)]
    Rust(cmd_rust::RustCommand),

    /// One short page per tracker issue for an AI agent to read before it starts: the issue, the
    /// files it names, their users and tests, the checks and the rules that apply
    Brief(cmd_brief::BriefArgs),

    /// Keep where one long task stands in a checkpoint page of the DIT workspace
    Checkpoint(cmd_checkpoint::CheckpointArgs),

    /// Prove one tracker issue is finished: committed, checks pass, users of a changed library,
    /// risk register, screenshots, checkpoint and issue status
    Done(cmd_done::DoneArgs),

    /// Refuse planning shorthand and AI attribution in commit messages and added comments
    /// (the commit-msg and pre-push hooks run it)
    CommitGuard {
        #[command(subcommand)]
        mode: cmd_commit_guard::CommitGuardMode,
        /// The page each `see:` line points at
        #[arg(long, global = true, env = "METAPHOR_COMMIT_GUARD_SEE", default_value = commit_guard::DEFAULT_SEE)]
        see: String,
    },

    /// Enter the classic interactive REPL.
    ///
    /// No longer the bare-TTY default: `metaphor` bare on a TTY now tries
    /// the interactive UI first and falls back here when `metaphor-ui` is
    /// not installed.
    Repl,

    /// Launch the interactive terminal UI (the `metaphor-ui` npm package, Node.js >= 20)
    ///
    /// Also the default when `metaphor` is run bare on a TTY; falls back to
    /// the REPL when the UI is not installed.
    Ui,

    /// Print the command tree as a manifest (drives the interactive UI's menus)
    Manifest {
        /// Emit machine-readable JSON (default: indented text tree)
        #[arg(long)]
        json: bool,
    },

    /// Workspace state at first sight: apps, environments, deployed versions, health
    Overview {
        /// Emit machine-readable JSON (default: compact text summary)
        #[arg(long)]
        json: bool,
    },

    /// Register a new project in the current workspace
    Add {
        /// Project name (must be unique within the workspace)
        name: String,

        /// Project type
        #[arg(long, value_enum)]
        project_type: cmd_add::CliProjectType,

        /// Project path (absolute or relative to workspace root)
        #[arg(long)]
        path: String,

        /// Git remote URL
        #[arg(long)]
        remote: Option<String>,

        /// Git ref to pin (tag, branch, or commit hash)
        #[arg(long = "ref")]
        git_ref: Option<String>,

        /// Other project names this one depends on (repeatable or comma-separated)
        #[arg(long = "depends-on", value_delimiter = ',')]
        depends_on: Vec<String>,

        /// Clone the remote into the project path immediately
        #[arg(long)]
        clone: bool,
    },

    /// Clone or update remote projects to their pinned ref
    Sync {
        /// Re-resolve refs even if metaphor.lock already has an entry
        #[arg(long)]
        update: bool,

        /// Only sync these projects (comma-separated)
        #[arg(long, value_delimiter = ',')]
        projects: Vec<String>,
    },

    /// Clone or fast-forward every working clone (apps, and modules developed in place)
    ///
    /// Works on each project with a remote and `pin: false`: clones it when its path is missing,
    /// and fast-forwards a clean clone to its upstream. A clone with uncommitted changes, a
    /// diverged branch, a detached HEAD or no upstream is left as it is and listed. Pinned
    /// projects stay with `sync`; the lock is never written.
    Pull {
        /// Only these projects (comma-separated)
        #[arg(long, value_delimiter = ',')]
        projects: Vec<String>,

        /// How many repositories to work on at once
        #[arg(long, default_value_t = 4)]
        parallel: usize,

        /// Report what would happen from local state; fetch and write nothing
        #[arg(long)]
        dry_run: bool,

        /// Print the outcome as JSON
        #[arg(long)]
        json: bool,
    },

    /// Manage plugin binaries (install, list)
    #[command(subcommand)]
    Plugin(PluginCommand),

    /// List plugin binaries visible to this metaphor install
    ///
    /// Retained for back-compat; equivalent to `metaphor plugin list`.
    #[command(hide = true)]
    Plugins {
        #[arg(long)]
        json: bool,
    },

    /// Manage the task result cache
    #[command(subcommand)]
    Cache(CacheCommand),

    /// Build Docker images for each project (docker build per project)
    Build {
        #[command(flatten)]
        flags: cmd_build::BuildFlags,
    },

    /// Generate workspace-level docker-compose.yml from per-project fragments
    #[command(subcommand)]
    Compose(ComposeCommand),

    /// Env-var schema validation (reads metaphor.env.yaml per project)
    #[command(subcommand)]
    Env(EnvCommand),

    /// Local docker compose lifecycle (up, down, logs, ps, restart, pull, build)
    ///
    /// Passthrough to metaphor-dev plugin. Reads `metaphor.deploy.yaml`.
    /// Run `metaphor docker --help` for full details.
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Docker {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Remote deployment (push, rollback, status, logs, migrate, exec)
    ///
    /// Passthrough to metaphor-dev plugin. Reads `metaphor.deploy.yaml`
    /// (or, for `deploy exec`, the workspace's `infra` project).
    /// Run `metaphor deploy --help` for full details.
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Deploy {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Chaos gate — run the workspace's fault-injection kit
    ///
    /// Passthrough to metaphor-dev plugin: forwards to
    /// `deployment/chaos/run.sh` in the workspace root. Dev stack only.
    /// Run `metaphor chaos --help` for full details.
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Chaos {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Remove stale build-artifact directories across projects
    Clean {
        /// Only consider directories older than this (e.g. 6h, 30d, 6w, 2m, 1y)
        #[arg(long, default_value = "30d")]
        older_than: String,

        /// Limit to the named projects (comma-separated)
        #[arg(long, value_delimiter = ',')]
        projects: Vec<String>,

        /// Actually delete. Without this, the command prints what would be freed.
        #[arg(long)]
        apply: bool,

        /// Emit machine-readable JSON
        #[arg(long)]
        json: bool,

        /// Skip per-directory sizing — faster on huge trees; reported sizes read as 0
        #[arg(long)]
        quick: bool,

        /// With --apply, refuse to delete more than this much without --yes (e.g. 10GB, 500MB)
        #[arg(long, value_name = "SIZE")]
        confirm_over: Option<String>,

        /// Bypass --confirm-over thresholds
        #[arg(long)]
        yes: bool,

        /// Also reclaim this workspace's Docker build-cache volumes (e.g. the dev
        /// stack's cargo_target). Scoped to the workspace compose project; data
        /// volumes (pgdata, miniodata, …) are never touched.
        #[arg(long)]
        docker: bool,

        /// With --docker, also empty volumes currently in use by a running
        /// container (forces a rebuild). Otherwise in-use volumes are only reported.
        #[arg(long)]
        include_running: bool,
    },

    // ====================================================================
    // metaphor-schema plugin
    // ====================================================================
    /// Schema parsing and code generation
    ///
    /// Passthrough to metaphor-schema plugin.
    /// Run `metaphor schema --help` for full details.
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Schema {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Webapp code generation commands
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Webapp {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    // ====================================================================
    // metaphor-codegen plugin
    // ====================================================================
    /// Laravel-style scaffolding commands (make:*)
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Make {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Module management commands (scaffolding)
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Module {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Application management commands (scaffolding)
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Apps {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Protocol buffer commands (buf/tonic operations)
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Proto {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Database migration commands
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Migration {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Database seeding commands
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Seed {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// List HTTP routes defined in the project
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Routes {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    // ====================================================================
    // metaphor-dev plugin
    // ====================================================================
    /// Development workflow commands
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Dev {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Code quality and linting commands
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Lint {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Test generation and management commands
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Test {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Documentation generation commands
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Docs {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Configuration validation and management commands
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Config {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Job scheduling commands
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Jobs {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    // ====================================================================
    // metaphor-agent plugin (Claude Code skills & subagents)
    // ====================================================================
    /// Install Claude Code skills and subagents into a project's .claude/
    ///
    /// Passthrough to metaphor-agent plugin.
    /// Run `metaphor agent --help` for full details.
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Agent {
        #[command(flatten)]
        run: run_many::RunFlags,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    // ====================================================================
    // orcargo
    // ====================================================================
    /// Check, show, update and roll back a Docker Compose stack
    ///
    /// Passthrough to orcargo, which reads the workspace's orcargo.yaml.
    /// Run `metaphor orcargo --help` for full details.
    // No run-many flags: a stack belongs to the workspace, not to a project, and
    // their result cache could answer with an old status.
    #[command(trailing_var_arg = true, allow_external_subcommands = true)]
    Orcargo {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Run a local Metaphor Factory workflow.
    #[command(disable_help_flag = true, disable_version_flag = true)]
    Factory {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<std::ffi::OsString>,
    },
}

#[derive(Subcommand)]
pub enum PluginCommand {
    /// Install a known plugin binary from its GitHub release
    Add {
        /// Plugin spec: <name>[@<version>], e.g. metaphor-dev@latest or metaphor-dev@0.1.0
        spec: String,
    },
    /// List plugin binaries visible to this metaphor install
    List {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum ComposeCommand {
    /// Merge each project's compose.fragment.yml into a single docker-compose.yml
    Generate {
        /// Output path (default: <workspace_root>/docker-compose.yml)
        #[arg(long)]
        out: Option<String>,
        /// Write to disk. Without this, generated YAML prints to stdout.
        #[arg(long)]
        write: bool,
    },
}

#[derive(Subcommand)]
pub enum EnvCommand {
    /// Validate that every required env var is present for each project
    Check {
        /// Limit to these projects
        #[arg(long, value_delimiter = ',')]
        projects: Vec<String>,
        /// Emit machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Check that the compose files, their .env.*.example files and the env vars each backend
    /// service reads agree, and that no compose default passes an empty value silently
    Contract {
        /// Workspace root (default: the workspace around the current folder)
        #[arg(long)]
        root: Option<PathBuf>,
        /// Folder of compose*.yaml and .env.*.example (default: <root>/deployment)
        #[arg(long)]
        deployment: Option<PathBuf>,
        /// A backend service checkout; repeat for several (default: each backend-service project)
        #[arg(long = "service")]
        services: Vec<PathBuf>,
        /// The reasoned exceptions (default: <deployment>/env-contract.allowlist, if present)
        #[arg(long)]
        allowlist: Option<PathBuf>,
        /// The page each `see:` line points at
        #[arg(long, env = "METAPHOR_ENV_CONTRACT_SEE")]
        see: Option<String>,
        /// Print findings only, not the list of documented defaults
        #[arg(long)]
        quiet: bool,
    },
}

#[derive(Subcommand)]
pub enum CacheCommand {
    /// Remove all cached task entries
    Clear,
    /// Show cache location, entry count, and total size
    Stats {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum ShowCommand {
    /// List every project (respects --json)
    Projects {
        #[arg(long)]
        json: bool,
    },
    /// Show one project by name (respects --json).
    /// If <name> is omitted, uses the project detected from cwd.
    Project {
        name: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

pub fn print_banner() {
    println!("{}", "⚡ Metaphor CLI".bright_green().bold());
    println!("{}", "Orchestrate independent project repos".cyan());
    println!();
}

fn main() -> Result<()> {
    // Bare invocation on a TTY enters the interactive REPL. Anywhere
    // stdin/stdout is piped (CI, `metaphor | less`, ...) stays
    // script-friendly: clap prints standard help and exits.
    let raw: Vec<_> = std::env::args_os().collect();
    let bare = raw.len() == 1;
    if bare && is_interactive_tty() {
        return run_default_interactive();
    }

    let cli = Cli::parse();

    if cli.verbose {
        std::env::set_var("RUST_LOG", "debug");
        env_logger::init();
    }

    // Machine-readable output is the whole of stdout: a banner ahead of it is not JSON. A git
    // hook's output is read by the person committing: a banner there is noise.
    if !matches!(cli.command, Command::Factory { .. })
        && !raw.iter().any(|a| a == "--json")
        && !matches!(cli.command, Command::CommitGuard { .. } | Command::Hooks(_) | Command::Shell(_) | Command::Checkpoint(_) | Command::Brief(_) | Command::Rust(_) | Command::Done(_) | Command::Env(EnvCommand::Contract { .. }))
    {
        print_banner();
    }
    dispatch(&cli)
}

fn is_interactive_tty() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// Bare `metaphor` on a TTY: launch the interactive UI. When the UI cannot
/// run (not installed, spawn failure, non-zero exit) fall back to the
/// classic REPL so the interactive surface is never empty.
fn run_default_interactive() -> Result<()> {
    print_banner();
    match cmd_ui::resolve_ui_binary() {
        Some(bin) => {
            if let Err(e) = cmd_ui::spawn_ui(&bin) {
                eprintln!("⚠ could not start the interactive UI: {e:#}");
                eprintln!("  falling back to the classic REPL.\n");
                return repl::run();
            }
            Ok(())
        }
        None => {
            eprintln!("{}", cmd_ui::INSTALL_HINT);
            eprintln!("\nEntering the classic REPL instead.\n");
            repl::run()
        }
    }
}

/// Dispatch a parsed `Cli` to its subcommand. Split out from `main` so the
/// REPL can re-enter dispatch after parsing each typed line.
pub fn dispatch(cli: &Cli) -> Result<()> {
    match &cli.command {
        // Core workspace commands
        Command::Init { name, template, bare } => cmd_init(name.clone(), template.clone(), *bare),
        Command::List => cmd_list(),
        Command::Graph { json, focus } => cmd_graph(*json, focus.as_deref()),
        Command::Show(sub) => cmd_show(sub),
        Command::Info { json } => {
            let cwd = std::env::current_dir()?;
            let (manifest, root) = metaphor_workspace::find_and_load(&cwd)?;
            cmd_info::cmd_info(&manifest, &root, &cwd, *json)
        }
        Command::Doctor { json } => {
            let cwd = std::env::current_dir()?;
            let (manifest, root) = metaphor_workspace::find_and_load(&cwd)?;
            cmd_doctor::cmd_doctor(&manifest, &root, *json)
        }
        Command::Rust(command) => {
            let status = cmd_rust::run(command);
            if status != 0 {
                std::process::exit(status);
            }
            Ok(())
        }
        Command::Done(args) => {
            let status = cmd_done::run(args);
            if status != 0 {
                std::process::exit(status);
            }
            Ok(())
        }
        Command::Brief(args) => {
            let status = cmd_brief::run(args);
            if status != 0 {
                std::process::exit(status);
            }
            Ok(())
        }
        Command::Checkpoint(args) => {
            let status = cmd_checkpoint::run(args);
            if status != 0 {
                std::process::exit(status);
            }
            Ok(())
        }
        Command::Shell(command) => {
            let status = cmd_shell::run(command);
            if status != 0 {
                std::process::exit(status);
            }
            Ok(())
        }
        Command::Hooks(command) => {
            let status = cmd_hooks::run(command)?;
            if status != 0 {
                std::process::exit(status);
            }
            Ok(())
        }
        Command::Env(EnvCommand::Contract {
            root,
            deployment,
            services,
            allowlist,
            see,
            quiet,
        }) => {
            let status = cmd_env_contract::run(&cmd_env_contract::ContractOptions {
                root: root.clone(),
                deployment: deployment.clone(),
                services: services.clone(),
                allowlist: allowlist.clone(),
                see: see.clone(),
                quiet: *quiet,
            });
            if status != 0 {
                std::process::exit(status);
            }
            Ok(())
        }
        Command::CommitGuard { mode, see } => {
            let status = cmd_commit_guard::run(mode, see);
            if status != 0 {
                std::process::exit(status);
            }
            Ok(())
        }
        Command::Repl => repl::run(),
        Command::Ui => cmd_ui::cmd_ui(),
        Command::Manifest { json } => manifest::cmd_manifest(*json),
        Command::Overview { json } => {
            let cwd = std::env::current_dir()?;
            let (manifest, root) = metaphor_workspace::find_and_load(&cwd)?;
            overview::cmd_overview(&manifest, &root, &cwd, *json)
        }
        Command::Add {
            name,
            project_type,
            path,
            remote,
            git_ref,
            depends_on,
            clone,
        } => cmd_add::cmd_add(cmd_add::AddArgs {
            name,
            project_type: *project_type,
            path,
            remote: remote.as_deref(),
            git_ref: git_ref.as_deref(),
            depends_on,
            clone: *clone,
        }),
        Command::Sync { update, projects } => {
            let cwd = std::env::current_dir()?;
            let (manifest, root) = metaphor_workspace::find_and_load(&cwd)?;
            cmd_sync::cmd_sync(
                &manifest,
                &root,
                &cmd_sync::SyncOptions {
                    update: *update,
                    projects: projects.clone(),
                },
            )
        }
        Command::Pull { projects, parallel, dry_run, json } => {
            let cwd = std::env::current_dir()?;
            let (manifest, root) = metaphor_workspace::find_and_load(&cwd)?;
            cmd_pull::cmd_pull(
                &manifest,
                &root,
                &cmd_pull::PullOptions {
                    projects: projects.clone(),
                    parallel: *parallel,
                    dry_run: *dry_run,
                    json: *json,
                },
            )
        }
        Command::Plugin(PluginCommand::Add { spec }) => cmd_plugin_add::cmd_plugin_add(spec),
        Command::Plugin(PluginCommand::List { json }) => cmd_plugins::cmd_plugins(*json),
        Command::Plugins { json } => cmd_plugins::cmd_plugins(*json),
        Command::Cache(sub) => cmd_cache(sub),
        Command::Build { flags } => {
            let cwd = std::env::current_dir()?;
            let (manifest, root) = metaphor_workspace::find_and_load(&cwd)?;
            cmd_build::cmd_build(&manifest, &root, flags)
        }
        Command::Compose(ComposeCommand::Generate { out, write }) => {
            let cwd = std::env::current_dir()?;
            let (manifest, root) = metaphor_workspace::find_and_load(&cwd)?;
            let output = match out {
                Some(p) => std::path::PathBuf::from(p),
                None => cmd_compose::default_output(&root),
            };
            cmd_compose::cmd_compose_generate(
                &manifest,
                &root,
                &cmd_compose::ComposeOptions {
                    output: &output,
                    dry_run: !*write,
                },
            )
        }
        Command::Env(EnvCommand::Check { projects, json }) => {
            let cwd = std::env::current_dir()?;
            let (manifest, root) = metaphor_workspace::find_and_load(&cwd)?;
            let filter = if projects.is_empty() {
                None
            } else {
                Some(projects.as_slice())
            };
            cmd_env::cmd_env_check(
                &manifest,
                &root,
                &cmd_env::EnvCheckOptions {
                    project_filter: filter,
                    json: *json,
                },
            )
        }
        Command::Clean {
            older_than,
            projects,
            apply,
            json,
            quick,
            confirm_over,
            yes,
            docker,
            include_running,
        } => {
            let cwd = std::env::current_dir()?;
            let (manifest, root) = metaphor_workspace::find_and_load(&cwd)?;
            let duration = cmd_clean::parse_older_than(older_than)?;
            let filter = if projects.is_empty() {
                None
            } else {
                Some(projects.as_slice())
            };
            let threshold = match confirm_over {
                Some(s) => Some(cmd_clean::parse_size(s)?),
                None => None,
            };
            cmd_clean::cmd_clean(
                &manifest,
                &root,
                &cmd_clean::CleanOptions {
                    older_than: duration,
                    project_filter: filter,
                    apply: *apply,
                    json: *json,
                    quick: *quick,
                    confirm_over: threshold,
                    yes: *yes,
                    docker: *docker,
                    include_running: *include_running,
                },
            )
        }

        // metaphor-schema plugin
        Command::Schema { run, args } => dispatch_plugin("metaphor-schema", None, args, run),
        Command::Webapp { run, args } => {
            dispatch_plugin("metaphor-schema", Some("generate:webapp"), args, run)
        }

        // metaphor-codegen plugin
        Command::Make { run, args } => dispatch_plugin("metaphor-codegen", Some("make"), args, run),
        Command::Module { run, args } => {
            dispatch_plugin("metaphor-codegen", Some("module"), args, run)
        }
        Command::Apps { run, args } => dispatch_plugin("metaphor-codegen", Some("apps"), args, run),
        Command::Proto { run, args } => {
            dispatch_plugin("metaphor-codegen", Some("proto"), args, run)
        }
        Command::Migration { run, args } => {
            dispatch_plugin("metaphor-codegen", Some("migration"), args, run)
        }
        Command::Seed { run, args } => dispatch_plugin("metaphor-codegen", Some("seed"), args, run),
        Command::Routes { run, args } => dispatch_plugin("metaphor-codegen", Some("routes"), args, run),

        // metaphor-dev plugin
        Command::Dev { run, args } => dispatch_plugin("metaphor-dev", Some("dev"), args, run),
        Command::Lint { run, args } => dispatch_plugin("metaphor-dev", Some("lint"), args, run),
        Command::Test { run, args } => dispatch_plugin("metaphor-dev", Some("test"), args, run),
        Command::Docs { run, args } => dispatch_plugin("metaphor-dev", Some("docs"), args, run),
        Command::Config { run, args } => dispatch_plugin("metaphor-dev", Some("config"), args, run),
        Command::Jobs { run, args } => dispatch_plugin("metaphor-dev", Some("jobs"), args, run),
        Command::Docker { run, args } => dispatch_plugin("metaphor-dev", Some("docker"), args, run),
        Command::Deploy { run, args } => dispatch_plugin("metaphor-dev", Some("deploy"), args, run),
        Command::Chaos { run, args } => dispatch_plugin("metaphor-dev", Some("chaos"), args, run),

        // metaphor-agent plugin
        Command::Agent { run, args } => dispatch_plugin("metaphor-agent", Some("agent"), args, run),

        Command::Orcargo { args } => plugin_env::passthrough_raw("orcargo", args),
        Command::Factory { args } => plugin_env::run_foreground("metaphor-factory", args),
    }
}

/// Dispatch a passthrough command. If `run.is_multi()`, fan out across the
/// selected projects; otherwise preserve the original single-shot behavior
/// (spawn once with inherited stdio, no cwd change).
fn dispatch_plugin(
    binary: &str,
    subcommand: Option<&str>,
    args: &[String],
    run: &run_many::RunFlags,
) -> Result<()> {
    if !run.is_multi() {
        // Reject flags that only make sense alongside --all / --projects /
        // --affected, so a typo doesn't silently behave as single-shot.
        if run.parallel != 1 {
            anyhow::bail!("--parallel requires one of --all, --projects, or --affected");
        }
        if run.continue_on_error {
            anyhow::bail!("--continue-on-error requires one of --all, --projects, or --affected");
        }
        if run.no_cache {
            anyhow::bail!("--no-cache requires one of --all, --projects, or --affected");
        }
        return match subcommand {
            Some(sub) => plugin_env::passthrough(binary, sub, args),
            None => plugin_env::passthrough_raw(binary, args),
        };
    }
    let (manifest, root) = metaphor_workspace::find_and_load(&std::env::current_dir()?)?;
    let selected = run_many::select_projects(&manifest, &root, run)?;
    run_many::dispatch(binary, subcommand, args, &selected, &root, run)
}

fn cmd_cache(sub: &CacheCommand) -> Result<()> {
    let (_manifest, root) = metaphor_workspace::find_and_load(&std::env::current_dir()?)?;
    let cache = cache::Cache::open(&root)?;
    match sub {
        CacheCommand::Clear => {
            let stats = cache.clear()?;
            println!(
                "Cleared {} entries ({} bytes) from {}",
                stats.removed,
                stats.bytes,
                cache.root().display()
            );
        }
        CacheCommand::Stats { json } => {
            let stats = cache.stats()?;
            let newest_iso = stats.newest.map(|t| {
                chrono::DateTime::<chrono::Utc>::from(t)
                    .format("%Y-%m-%dT%H:%M:%SZ")
                    .to_string()
            });
            if *json {
                let payload = json_envelope(serde_json::json!({
                    "root": stats.root.display().to_string(),
                    "entries": stats.entries,
                    "bytes": stats.bytes,
                    "newest": newest_iso,
                }));
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                println!("root:    {}", stats.root.display());
                println!("entries: {}", stats.entries);
                println!("bytes:   {}", stats.bytes);
                match newest_iso {
                    Some(iso) => println!("newest:  {iso}"),
                    None => println!("newest:  (empty)"),
                }
            }
        }
    }
    Ok(())
}

/// The canonical workspace template. `metaphor init <name>` clones this and stamps the `__project__`
/// placeholder — the workspace analogue of how `module create` clones `backbone-module`. SSH by default
/// because the template repo is private; override with `--template` (e.g. an HTTPS URL if it's public).
const WORKSPACE_TEMPLATE_REPO: &str = "git@github.com:faridlab/metaphor-workspace.git";

fn cmd_init(name: Option<String>, template: Option<String>, bare: bool) -> Result<()> {
    let cwd = std::env::current_dir()?;

    // `--bare`, or no name: the original behavior — just write an empty metaphor.yaml in the current dir.
    if bare || name.is_none() {
        let path = metaphor_workspace::init(&cwd)?;
        println!("Initialized empty metaphor workspace at {}", path.display());
        if name.is_none() {
            println!("  (tip: `metaphor init <name>` clones the workspace template instead of an empty manifest)");
        }
        return Ok(());
    }

    let name = name.unwrap();
    let dest = cwd.join(&name);
    if dest.exists() {
        return Err(anyhow::anyhow!("'{}' already exists in this directory", name));
    }
    let repo = template.as_deref().unwrap_or(WORKSPACE_TEMPLATE_REPO);

    // Scaffold by cloning the workspace template (shallow).
    println!("📥 Cloning workspace template from {repo}");
    let status = std::process::Command::new("git")
        .args(["clone", "--depth", "1", repo, &name])
        .status()
        .context("failed to run `git clone` (is git installed and on PATH?)")?;
    if !status.success() {
        return Err(anyhow::anyhow!(
            "git clone of {repo} failed — ensure the repo is reachable and you have access \
             (if it is private, pass --template with an SSH URL, e.g. git@github.com:faridlab/metaphor-workspace.git)."
        ));
    }

    // Detach from the template repo: this is a fresh workspace, not a fork.
    let _ = std::fs::remove_dir_all(dest.join(".git"));

    // Stamp the `__project__` / `__PROJECT__` placeholder into the workspace name across all text files.
    let stamped = stamp_placeholder(&dest, &name)?;

    // Replace the template's own usage-guide README with a minimal PRODUCT readme for the new workspace.
    write_product_readme(&dest, &name)?;

    // Fresh git history for the new workspace.
    let _ = std::process::Command::new("git").args(["init", "-q"]).current_dir(&dest).status();

    println!("✅ Workspace '{}' created from the metaphor-workspace template ({} file(s) stamped)", name, stamped);
    println!("   Next: cd {name} && metaphor sync && metaphor doctor");
    Ok(())
}

/// Overwrite the cloned template's usage-guide README with a minimal product README for the new workspace.
fn write_product_readme(dir: &Path, name: &str) -> Result<()> {
    let readme = format!(
        "# {name}\n\
         \n\
         A product workspace built on the [Metaphor](https://github.com/faridlab/metaphor-cli) framework.\n\
         Framework and domain modules are pinned in [`metaphor.yaml`](metaphor.yaml) and synced into\n\
         `modules/` (read-only) by `metaphor sync`; application code lives in `apps/`.\n\
         \n\
         ## Develop\n\
         \n\
         ```bash\n\
         metaphor sync                       # pull the pinned modules into modules/\n\
         metaphor doctor                     # tooling + upstream health\n\
         metaphor module create {name}-catalog   # scaffold a domain module\n\
         metaphor apps generate {name}-service    # scaffold a backend-service app\n\
         metaphor migration run-all          # bring DBs up to date\n\
         metaphor dev serve                  # run the current app\n\
         ```\n\
         \n\
         ## Deploy\n\
         \n\
         A single-VPS Docker stack lives in [`deployment/`](deployment/) (compose + Caddy + Grafana/Loki/\n\
         Prometheus + Postgres backups). See the runbooks in [`docs/`](docs/) — local development, production\n\
         deployment, release, and VPS setup.\n\
         \n\
         > Scaffolded from the [`metaphor-workspace`](https://github.com/faridlab/metaphor-workspace) template.\n"
    );
    std::fs::write(dir.join("README.md"), readme).context("writing product README.md")?;
    Ok(())
}

/// Replace the `__project__` (lowercase, for identifiers) and `__PROJECT__` (for prose/titles) template
/// placeholders with `name` across every UTF-8 text file under `dir`. Returns the number of files changed.
fn stamp_placeholder(dir: &Path, name: &str) -> Result<usize> {
    // Capitalized form for prose/titles: first letter upper, rest as-is.
    let mut pascal = String::new();
    let mut chars = name.chars();
    if let Some(c) = chars.next() {
        pascal.extend(c.to_uppercase());
        pascal.push_str(chars.as_str());
    }
    let mut changed = 0usize;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(p) = stack.pop() {
        for entry in std::fs::read_dir(&p)?.flatten() {
            let path = entry.path();
            let ft = entry.file_type()?;
            if ft.is_dir() {
                if path.file_name().and_then(|n| n.to_str()) == Some(".git") {
                    continue;
                }
                stack.push(path);
            } else if ft.is_file() {
                let Ok(text) = std::fs::read_to_string(&path) else { continue }; // skip binaries
                if text.contains("__project__") || text.contains("__PROJECT__") {
                    let new = text.replace("__project__", name).replace("__PROJECT__", &pascal);
                    std::fs::write(&path, new).with_context(|| format!("stamping {}", path.display()))?;
                    changed += 1;
                }
            }
        }
    }
    Ok(changed)
}

fn cmd_list() -> Result<()> {
    let cwd = std::env::current_dir()?;
    let manifest = metaphor_workspace::load(&cwd)?;
    let refs = metaphor_workspace::effective_refs(&manifest, &cwd)?;
    print_projects_table(&manifest, &refs);
    Ok(())
}

/// Wrap a payload in the stable `{ "version": 1, "data": ... }` envelope.
/// Bumping the outer schema version becomes a one-line change here.
fn json_envelope(data: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "version": 1, "data": data })
}

/// How a project's ref reads in the listings: as written, or marked as taken from the lock.
fn ref_label(p: &metaphor_workspace::Project, refs: &std::collections::BTreeMap<String, Option<String>>) -> String {
    match (refs.get(&p.name).cloned().flatten(), &p.git_ref) {
        (Some(r), None) => format!("{r} (from Cargo.lock)"),
        (Some(r), Some(_)) => r,
        (None, _) => "HEAD".to_string(),
    }
}

fn print_projects_table(
    manifest: &metaphor_workspace::Manifest,
    refs: &std::collections::BTreeMap<String, Option<String>>,
) {
    if manifest.projects.is_empty() {
        println!("No projects registered.");
        return;
    }
    println!("{} project(s):", manifest.projects.len());
    for p in &manifest.projects {
        if p.remote.is_some() {
            let remote = p.remote.as_deref().unwrap();
            let ref_info = ref_label(p, refs);
            println!(
                "  - {} [{:?}] path={} remote={} ref={}",
                p.name, p.project_type, p.path, remote, ref_info
            );
        } else {
            println!(
                "  - {} [{:?}] path={}",
                p.name, p.project_type, p.path
            );
        }
    }
}

fn cmd_graph(json: bool, focus: Option<&str>) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let manifest = metaphor_workspace::load(&cwd)?;
    let mut g = graph::Graph::from_manifest(&manifest);
    if let Some(name) = focus {
        g = g.focus(name)?;
    }
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json_envelope(g.to_json_data()))?
        );
    } else if manifest.projects.is_empty() {
        println!("No projects registered.");
    } else {
        print!("{}", g.render_text());
    }
    Ok(())
}

fn cmd_show(sub: &ShowCommand) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let (manifest, root) = metaphor_workspace::find_and_load(&cwd)?;
    let refs = metaphor_workspace::effective_refs(&manifest, &root)?;
    match sub {
        ShowCommand::Projects { json } => {
            if *json {
                let payload = json_envelope(serde_json::json!({
                    "projects": &manifest.projects
                }));
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                print_projects_table(&manifest, &refs);
            }
        }
        ShowCommand::Project { name, json } => {
            let p = match name {
                Some(n) => manifest.find_project(n)?,
                None => manifest.current_project(&root, &cwd).ok_or_else(|| {
                    anyhow::anyhow!("not inside a registered project (cd into one or pass a name)")
                })?,
            };
            let absolute = p.resolved_path(&root);
            if *json {
                let payload = json_envelope(serde_json::json!({
                    "project": p,
                    "resolved_path": absolute,
                }));
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                println!("name:        {}", p.name);
                println!("type:        {:?}", p.project_type);
                println!("path:        {}", p.path);
                println!("resolved:    {}", absolute.display());
                if let Some(remote) = &p.remote {
                    println!("remote:      {}", remote);
                    println!("ref:         {}", ref_label(p, &refs));
                }
                if p.depends_on.is_empty() {
                    println!("depends_on:  (none)");
                } else {
                    println!("depends_on:  {}", p.depends_on.join(", "));
                }
            }
        }
    }
    Ok(())
}
