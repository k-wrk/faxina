use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use rayon::prelude::*;

use crate::git;
use crate::model::Project;

const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "Pods",
    "DerivedData",
    "__pycache__",
    "venv",
    "env",
];

const MTIME_SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "Pods",
    "DerivedData",
    "__pycache__",
    "venv",
    "env",
    ".venv",
    ".next",
    ".nuxt",
    ".gradle",
    ".dart_tool",
    ".idea",
    ".vscode",
];

const PROJECT_MARKERS: &[&str] = &[
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "setup.py",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "composer.json",
    "Gemfile",
    "pubspec.yaml",
    "mix.exs",
    "Package.swift",
    "Podfile",
    "deno.json",
    "CMakeLists.txt",
];

#[derive(Debug, Clone)]
pub struct ScanResult {
    pub projects: Vec<Project>,
    pub total_bytes: u64,
    pub total_files: u64,
    pub duration_ms: u128,
}

pub fn default_roots() -> Vec<PathBuf> {
    if let Some(home) = dirs::home_dir() {
        let project = home.join("Project");
        if project.is_dir() {
            return vec![project];
        }
    }
    std::env::current_dir()
        .map(|p| vec![p])
        .unwrap_or_else(|_| vec![PathBuf::from(".")])
}

pub fn scan(roots: &[PathBuf], max_depth: usize) -> ScanResult {
    let start = Instant::now();
    let normalized_roots: Vec<PathBuf> = roots
        .iter()
        .map(|r| fs::canonicalize(r).unwrap_or_else(|_| r.clone()))
        .collect();

    let mut discovered: Vec<(PathBuf, PathBuf)> = Vec::new();
    for root in &normalized_roots {
        if !root.is_dir() {
            continue;
        }
        let mut found = Vec::new();
        discover(root, 0, max_depth, &mut found);
        for path in found {
            discovered.push((root.clone(), path));
        }
    }

    let mut projects: Vec<Project> = discovered
        .into_par_iter()
        .map(|(root, path)| build_project(root, path))
        .collect();

    projects.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });

    let total_bytes = projects.iter().map(|p| p.size_bytes).sum();
    let total_files = projects.iter().map(|p| p.file_count).sum();

    ScanResult {
        projects,
        total_bytes,
        total_files,
        duration_ms: start.elapsed().as_millis(),
    }
}

fn discover(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if is_project(dir) {
        out.push(dir.to_path_buf());
        return;
    }
    if depth >= max_depth {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries
        .flatten()
        .filter_map(|entry| {
            let ft = entry.file_type().ok()?;
            if !ft.is_dir() {
                return None;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || SKIP_DIRS.contains(&name.as_ref()) {
                return None;
            }
            Some(entry.path())
        })
        .collect();
    children.sort();
    for child in children {
        discover(&child, depth + 1, max_depth, out);
    }
}

fn is_project(dir: &Path) -> bool {
    if dir.join(".git").exists() {
        return true;
    }
    PROJECT_MARKERS
        .iter()
        .any(|marker| dir.join(marker).exists())
}

fn build_project(root: PathBuf, path: PathBuf) -> Project {
    let name = path
        .strip_prefix(&root)
        .ok()
        .filter(|rel| !rel.as_os_str().is_empty())
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned())
        });
    let (size_bytes, file_count, modified) = dir_stats(&path);
    let git = git::preflight(&path);
    Project {
        root,
        path,
        name,
        size_bytes,
        file_count,
        modified,
        git,
    }
}

fn dir_stats(path: &Path) -> (u64, u64, Option<SystemTime>) {
    let mut stack = vec![(path.to_path_buf(), true)];
    let mut size_bytes: u64 = 0;
    let mut file_count: u64 = 0;
    let mut modified: Option<SystemTime> = None;

    while let Some((dir, track_mtime)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let child_track = track_mtime && !MTIME_SKIP_DIRS.contains(&name.as_ref());
                stack.push((entry.path(), child_track));
            } else if ft.is_file() {
                if let Ok(meta) = entry.metadata() {
                    size_bytes = size_bytes.saturating_add(meta.len());
                    file_count += 1;
                    if track_mtime {
                        if let Ok(mtime) = meta.modified() {
                            modified = Some(match modified {
                                Some(current) => current.max(mtime),
                                None => mtime,
                            });
                        }
                    }
                }
            }
        }
    }

    (size_bytes, file_count, modified)
}
