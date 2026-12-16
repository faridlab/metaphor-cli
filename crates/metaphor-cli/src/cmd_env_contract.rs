//! `metaphor env contract`: the compose files, their `.env.*.example` files and the variables each
//! backend service reads agree. The checks live in `env_contract`; this file finds the inputs and
//! prints the report.

use crate::env_contract::{self, Inputs};
use metaphor_workspace::ProjectType;
use std::path::{Path, PathBuf};

/// The handbook section on the env contract, used when `--see` is not given.
pub const DEFAULT_SEE: &str =
    "https://github.com/faridlab/metaphor-cli/blob/main/docs/cli-reference.md#metaphor-env-contract";

pub struct ContractOptions {
    pub root: Option<PathBuf>,
    pub deployment: Option<PathBuf>,
    pub services: Vec<PathBuf>,
    pub allowlist: Option<PathBuf>,
    pub see: Option<String>,
    pub quiet: bool,
}

fn absolute(base: &Path, path: &Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    joined.canonicalize().unwrap_or(joined)
}

/// The backend services the manifest lists, each named by its path when there are several.
fn manifest_services(root: &Path) -> Vec<(String, PathBuf)> {
    let Ok(manifest) = metaphor_workspace::load(root) else {
        return Vec::new();
    };
    let services: Vec<_> = manifest
        .projects
        .iter()
        .filter(|p| matches!(p.project_type, ProjectType::BackendService))
        .collect();
    let several = services.len() > 1;
    services
        .into_iter()
        .map(|p| {
            let label = if several {
                p.path.clone()
            } else {
                String::new()
            };
            (label, p.resolved_path(root))
        })
        .collect()
}

/// Run the check and print its report; the exit status is 0 clean, 1 findings, 2 not run.
#[must_use]
pub fn run(opts: &ContractOptions) -> i32 {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let root = match &opts.root {
        Some(root) => absolute(&cwd, root),
        None => match metaphor_workspace::find_and_load(&cwd) {
            Ok((_, root)) => root,
            Err(error) => {
                eprintln!("env-contract: cannot find the workspace ({error}); pass --root");
                return 2;
            }
        },
    };
    let deployment = opts
        .deployment
        .as_ref()
        .map_or_else(|| root.join("deployment"), |d| absolute(&cwd, d));
    let services = if opts.services.is_empty() {
        manifest_services(&root)
    } else {
        let several = opts.services.len() > 1;
        opts.services
            .iter()
            .map(|s| {
                let path = absolute(&cwd, s);
                let label = if several {
                    path.strip_prefix(&root)
                        .unwrap_or(&path)
                        .display()
                        .to_string()
                } else {
                    String::new()
                };
                (label, path)
            })
            .collect()
    };
    let (allowlist, allowlist_required) = match &opts.allowlist {
        Some(file) => (absolute(&cwd, file), true),
        None => (deployment.join("env-contract.allowlist"), false),
    };
    let shown = |path: &Path| {
        path.strip_prefix(&root)
            .unwrap_or(path)
            .display()
            .to_string()
    };
    let allowlist_shown = shown(&allowlist);
    let deployment_shown = shown(&deployment);
    let see = opts.see.as_deref().unwrap_or(DEFAULT_SEE);
    let inputs = Inputs {
        root: root.clone(),
        deployment,
        services,
        allowlist,
        allowlist_required,
    };
    let report = match env_contract::check(&inputs) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("env-contract: could not run ({error})");
            return 2;
        }
    };
    for line in &report.skipped {
        println!("{line}");
    }
    if let Some(error) = &report.unreadable {
        eprintln!("env-contract: cannot read the service: {error}");
        let lines = env_contract::render(
            &[("service-unreadable", error.clone())],
            &allowlist_shown,
            &deployment_shown,
            see,
        );
        for line in lines.iter().skip(1) {
            eprintln!("{line}");
        }
        return 2;
    }
    if !opts.quiet && !report.defaults.is_empty() {
        println!(
            "env-contract: {} references carry a real default (documented fallbacks, not failures):",
            report.defaults.len()
        );
        for line in &report.defaults {
            println!("  {line}");
        }
    }
    if !report.findings.is_empty() {
        eprintln!("FAIL env-contract: {} finding(s)", report.findings.len());
        for line in env_contract::render(&report.findings, &allowlist_shown, &deployment_shown, see)
        {
            eprintln!("{line}");
        }
        return 1;
    }
    println!(
        "ok   env-contract: {} compose files against their examples, {} service reads checked",
        report.stacks, report.reads
    );
    0
}
