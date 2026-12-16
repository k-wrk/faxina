use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::UNIX_EPOCH;

use clap::{Parser, Subcommand};
use serde_json::json;

use faxina::{scanner, tui, util};

#[derive(Parser, Debug)]
#[command(
    name = "faxina",
    version,
    about = "TUI for safe project cleanup (verified push + system trash)"
)]
struct Cli {
    /// Folders to scan. When provided, starts scanning immediately (e.g. faxina .)
    #[arg(value_name = "PATH")]
    paths: Vec<PathBuf>,
    /// Root folder to scan (can be repeated)
    #[arg(long, global = true, value_name = "DIR")]
    root: Vec<PathBuf>,
    /// Maximum project discovery depth
    #[arg(long, global = true, default_value_t = 4)]
    depth: usize,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Open the TUI (default)
    Tui {
        /// Folders to scan
        #[arg(value_name = "PATH")]
        paths: Vec<PathBuf>,
    },
    /// List projects without opening the TUI
    Scan {
        /// Output as JSON
        #[arg(long)]
        json: bool,
        /// Folders to scan
        #[arg(value_name = "PATH")]
        paths: Vec<PathBuf>,
    },
}

fn explicit_roots(
    top_paths: &[PathBuf],
    cli_roots: &[PathBuf],
    sub_paths: &[PathBuf],
) -> Option<Vec<PathBuf>> {
    let mut all: Vec<PathBuf> = Vec::new();
    all.extend(top_paths.iter().cloned());
    all.extend(cli_roots.iter().cloned());
    all.extend(sub_paths.iter().cloned());
    if all.is_empty() {
        None
    } else {
        Some(
            all.iter()
                .map(|path| fs::canonicalize(path).unwrap_or_else(|_| path.clone()))
                .collect(),
        )
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        None => run_tui(&cli.paths, &cli.root, cli.depth),
        Some(Command::Tui { paths }) => {
            let mut all_paths = cli.paths.clone();
            all_paths.extend(paths);
            run_tui(&all_paths, &cli.root, cli.depth)
        }
        Some(Command::Scan { json, paths }) => {
            let roots =
                explicit_roots(&cli.paths, &cli.root, &paths).unwrap_or_else(tui::suggested_roots);
            run_scan(&roots, cli.depth, json)
        }
    }
}

fn run_tui(paths: &[PathBuf], roots: &[PathBuf], depth: usize) -> ExitCode {
    let explicit = explicit_roots(paths, roots, &[]);
    let (scan_roots, auto_scan) = match explicit {
        Some(resolved) => (resolved, true),
        None => (tui::suggested_roots(), false),
    };
    match tui::run(scan_roots, depth, auto_scan) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("TUI error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_scan(roots: &[PathBuf], depth: usize, json_output: bool) -> ExitCode {
    let missing: Vec<String> = roots
        .iter()
        .filter(|root| !root.exists())
        .map(|root| root.display().to_string())
        .collect();
    if missing.len() == roots.len() {
        eprintln!("no root exists: {}", missing.join(", "));
        return ExitCode::FAILURE;
    }
    for path in &missing {
        eprintln!("warning: root does not exist and will be ignored: {path}");
    }

    let result = scanner::scan(roots, depth);

    if json_output {
        let projects: Vec<_> = result
            .projects
            .iter()
            .map(|project| {
                let updated_unix = project
                    .modified
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|duration| duration.as_secs());
                json!({
                    "name": project.name,
                    "path": project.path.display().to_string(),
                    "root": project.root.display().to_string(),
                    "size_bytes": project.size_bytes,
                    "file_count": project.file_count,
                    "updated_unix": updated_unix,
                    "state": project.git,
                    "badge": project.git.badge(),
                    "reason": project.git.reason(),
                    "selectable": project.git.can_select(),
                    "blocked": project.git.is_blocked(),
                })
            })
            .collect();
        let output = json!({
            "roots": roots.iter().map(|r| r.display().to_string()).collect::<Vec<_>>(),
            "projects": projects,
            "total_bytes": result.total_bytes,
            "total_files": result.total_files,
            "duration_ms": result.duration_ms,
        });
        match serde_json::to_string_pretty(&output) {
            Ok(text) => println!("{text}"),
            Err(err) => {
                eprintln!("failed to serialize JSON: {err}");
                return ExitCode::FAILURE;
            }
        }
        return ExitCode::SUCCESS;
    }

    println!(
        "{:<10} {:<11} {:<17} {:<15} PROJECT",
        "SIZE", "UPDATED", "STATE", "ACTION"
    );
    let now = std::time::SystemTime::now();
    for project in &result.projects {
        let action = match &project.git {
            faxina::model::GitState::Synced { .. } => "trash",
            faxina::model::GitState::Ahead { .. } => "push+trash",
            faxina::model::GitState::NoGit => "override (x)",
            _ => "blocked",
        };
        println!(
            "{:<10} {:<11} {:<17} {:<15} {}",
            util::format_bytes(project.size_bytes),
            util::format_age(project.modified, now),
            project.git.badge(),
            action,
            project.name
        );
    }
    let selectable = result
        .projects
        .iter()
        .filter(|p| p.git.can_select())
        .count();
    let blocked = result
        .projects
        .iter()
        .filter(|p| p.git.is_blocked() || p.git.is_no_git())
        .count();
    println!();
    println!(
        "{} project(s) · {} · {} file(s) · {} ready · {} blocked · scan in {} ms",
        result.projects.len(),
        util::format_bytes(result.total_bytes),
        result.total_files,
        selectable,
        blocked,
        result.duration_ms
    );
    ExitCode::SUCCESS
}
